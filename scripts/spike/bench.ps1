<#
.SYNOPSIS
  Prep Stick spike benchmark (Windows). Same measurements and output as bench.sh.

.DESCRIPTION
  Against a stick root, measures:
    1. sequential read speed of the model file (unbuffered read, so the Windows file cache is bypassed when the drive allows it)
    2. engine load time: llama-server start until GET /health returns 200
    3. time to first token and generation speed from one real streamed chat request
    4. prompt and generation speed from llama-bench (pp512, tg128)
  Prints a markdown table row (for docs/spike-results.md) and a JSON object.
  Talks to 127.0.0.1 only. Windows only (Windows PowerShell 5.1 or PowerShell 7). Use bench.sh on macOS and Linux.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File E:\scripts\spike\bench.ps1 -StickRoot E:\ -Label "i5-10210U 8GB"

.NOTES
  For a cold engine load, unplug and replug the stick (or reboot) before running. Windows has
  no unprivileged way to drop one file from the cache; the read test bypasses it, the load test cannot.
#>
param(
  [Parameter(Mandatory = $true)][string]$StickRoot,
  [string]$Label = $env:COMPUTERNAME,
  [string]$EngineDir = "",
  [string]$Model = "",
  [int]$Port = 0,
  [int]$Ctx = 0,
  [switch]$CpuOnly,
  [switch]$SkipBench,
  [string]$JsonOut = ""
)

$ErrorActionPreference = "Stop"
$Prompt = "Explain in about 150 words how to make water safe to drink by boiling it."
$MaxTok = 256
if ($env:OS -ne "Windows_NT") { throw "bench.ps1 is for Windows. Use scripts/spike/bench.sh on macOS and Linux." }
$StickRoot = (Resolve-Path $StickRoot).Path

function Get-Now { [System.Diagnostics.Stopwatch]::GetTimestamp() / [double][System.Diagnostics.Stopwatch]::Frequency }

# ---- host facts ----
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
$ramBytes = [double](Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
$osVer = (Get-CimInstance Win32_OperatingSystem).Caption
$ramGiB = [math]::Round($ramBytes / 1GB, 1)
$arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()

# ---- engine ----
if (-not $EngineDir) {
  foreach ($b in @("vulkan", "cuda", "cpu", "cpu-avx2", "cpu-baseline")) {
    $d = Join-Path $StickRoot "bin\windows-x64\engine-$b"
    if (Test-Path (Join-Path $d "llama-server.exe")) { $EngineDir = $d; break }
  }
}
$server = Join-Path $EngineDir "llama-server.exe"
$benchExe = Join-Path $EngineDir "llama-bench.exe"
if (-not (Test-Path $server)) { throw "no llama-server found; pass -EngineDir" }
$backend = (Split-Path $EngineDir -Leaf) -replace "^engine-", ""
if ($CpuOnly) { $backend += " (cpu-only)" }
$engineVer = ((& $server --version 2>&1 | Out-String) | Select-String -Pattern "build \d+").Matches.Value
if (-not $engineVer) { $engineVer = "unknown" }

# ---- model ----
$modelsDir = Join-Path $StickRoot "models"
$manifest = Get-Content (Join-Path $modelsDir "manifest.json") -Raw | ConvertFrom-Json
if (-not $Model) {
  $entry = $manifest.models | Where-Object { $_.tier -eq "standard" } | Select-Object -First 1
  if (-not $entry) { $entry = $manifest.models[0] }
  $Model = Join-Path $modelsDir $entry.file
} else {
  $entry = $manifest.models | Where-Object { $_.file -eq (Split-Path $Model -Leaf) } | Select-Object -First 1
}
if (-not (Test-Path $Model)) { throw "model not found: $Model" }
if ($Ctx -le 0) { $Ctx = if ($entry -and $entry.context_length) { [int]$entry.context_length } else { 8192 } }
$modelBytes = (Get-Item $Model).Length
$device = Split-Path $Model -Qualifier

if ($Port -le 0) {
  $l = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0); $l.Start()
  $Port = $l.LocalEndpoint.Port; $l.Stop()
}
$base = "http://127.0.0.1:$Port"

Write-Host "== Prep Stick spike: $Label"
Write-Host "   host:   $cpu, $ramGiB GiB, $osVer ($arch)"
Write-Host "   engine: $EngineDir ($engineVer)"
Write-Host "   model:  $Model ($modelBytes bytes) on $device"

# ---- 1. read speed ----
Write-Host "-- 1/4 sequential read of the model file"
$chunk = 8MB
$buf = New-Object byte[] $chunk
$cacheMode = "unbuffered"
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$total = 0
try {
  # FILE_FLAG_NO_BUFFERING (0x20000000): read straight from the device, skip the file cache.
  $opts = [System.IO.FileOptions]0x20000000
  $fs = New-Object System.IO.FileStream($Model, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read, 1, $opts)
} catch {
  $cacheMode = "none (may be warm)"
  $fs = New-Object System.IO.FileStream($Model, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read, 1)
}
try {
  $sw.Restart()
  while (($n = $fs.Read($buf, 0, $chunk)) -gt 0) { $total += $n }
} catch {
  # Some drives reject unaligned unbuffered reads; fall back to a normal read.
  $fs.Dispose()
  $cacheMode = "none (unbuffered read failed)"
  $fs = [System.IO.File]::OpenRead($Model); $total = 0; $sw.Restart()
  while (($n = $fs.Read($buf, 0, $chunk)) -gt 0) { $total += $n }
} finally { $fs.Dispose() }
$readSecs = $sw.Elapsed.TotalSeconds
$read = [ordered]@{ bytes = $total; seconds = [math]::Round($readSecs, 3); mb_per_s = [math]::Round($total / 1e6 / $readSecs, 1); cache = $cacheMode }
Write-Host ("   " + ($read | ConvertTo-Json -Compress))

# ---- 2. engine load ----
Write-Host "-- 2/4 engine load"
$log = [System.IO.Path]::GetTempFileName()
$serverArgs = @("--host", "127.0.0.1", "--port", "$Port", "--model", "`"$Model`"", "--alias", "bench",
  "--ctx-size", "$Ctx", "--parallel", "1", "--jinja", "--no-ui", "--offline", "--cache-ram", "0")
if ($CpuOnly) { $serverArgs += @("--device", "none", "--gpu-layers", "0") }
$proc = Start-Process -FilePath $server -ArgumentList $serverArgs -PassThru -NoNewWindow `
  -RedirectStandardError $log -RedirectStandardOutput "$log.out"

function Get-Health([string]$url) {
  try {
    $req = [System.Net.HttpWebRequest]::Create("$url/health"); $req.Timeout = 2000
    $resp = $req.GetResponse(); $code = [int]$resp.StatusCode
    $body = (New-Object System.IO.StreamReader($resp.GetResponseStream())).ReadToEnd(); $resp.Close()
    return @{ code = $code; body = $body }
  } catch [System.Net.WebException] {
    if ($_.Exception.Response) {
      $r = $_.Exception.Response; $code = [int]$r.StatusCode
      $body = (New-Object System.IO.StreamReader($r.GetResponseStream())).ReadToEnd(); $r.Close()
      return @{ code = $code; body = $body }
    }
    return $null
  }
}

$t0 = Get-Now; $upS = $null; $readyS = $null; $statuses = @()
try {
  while (((Get-Now) - $t0) -lt 300) {
    if ($proc.HasExited) { break }
    $h = Get-Health $base
    if ($h) {
      $t = [math]::Round((Get-Now) - $t0, 2)
      if ($null -eq $upS) { $upS = $t }
      if ($statuses.Count -eq 0 -or $statuses[-1].code -ne $h.code) {
        $statuses += [ordered]@{ t = $t; code = $h.code; body = $h.body.Substring(0, [math]::Min(200, $h.body.Length)) }
      }
      if ($h.code -eq 200) { $readyS = $t; break }
    }
    Start-Sleep -Milliseconds 100
  }
  $health = [ordered]@{ up_s = $upS; ready_s = $readyS; statuses = $statuses; cache = "unknown (replug the stick for a cold load)" }
  Write-Host ("   " + ($health | ConvertTo-Json -Compress -Depth 4))
  if ($null -eq $readyS) { Get-Content $log -Tail 20 | Write-Host; throw "engine did not become ready" }

  # ---- 3. one real chat request ----
  Write-Host "-- 3/4 streamed chat request"
  $body = @{
    messages = @(@{ role = "user"; content = $Prompt }); stream = $true; max_tokens = $MaxTok
    temperature = 0.7; top_p = 0.8; top_k = 20; chat_template_kwargs = @{ enable_thinking = $false }
  } | ConvertTo-Json -Depth 5
  $req = [System.Net.HttpWebRequest]::Create("$base/v1/chat/completions")
  $req.Method = "POST"; $req.ContentType = "application/json"; $req.Timeout = 600000; $req.ReadWriteTimeout = 600000
  $bytes = [System.Text.Encoding]::UTF8.GetBytes($body)
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  $rs = $req.GetRequestStream(); $rs.Write($bytes, 0, $bytes.Length); $rs.Close()
  $resp = $req.GetResponse()
  $reader = New-Object System.IO.StreamReader($resp.GetResponseStream())
  $firstAny = $null; $firstContent = $null; $timings = $null; $chars = 0
  while ($null -ne ($line = $reader.ReadLine())) {
    if (-not $line.StartsWith("data: ")) { continue }
    $data = $line.Substring(6)
    if ($data -eq "[DONE]") { break }
    $ev = $data | ConvertFrom-Json
    if ($ev.timings) { $timings = $ev.timings }
    foreach ($ch in $ev.choices) {
      $d = $ch.delta
      if (($d.reasoning_content -or $d.content) -and $null -eq $firstAny) { $firstAny = $sw.Elapsed.TotalSeconds }
      if ($d.content) {
        if ($null -eq $firstContent) { $firstContent = $sw.Elapsed.TotalSeconds }
        $chars += $d.content.Length
      }
    }
  }
  $resp.Close()
  $chat = [ordered]@{
    ttft_s = if ($null -ne $firstAny) { [math]::Round($firstAny, 3) } else { $null }
    first_content_s = if ($null -ne $firstContent) { [math]::Round($firstContent, 3) } else { $null }
    total_s = [math]::Round($sw.Elapsed.TotalSeconds, 3); content_chars = $chars
  }
  if ($timings) {
    $chat.prompt_tokens = $timings.prompt_n; $chat.prompt_tok_s = [math]::Round($timings.prompt_per_second, 1)
    $chat.gen_tokens = $timings.predicted_n; $chat.gen_tok_s = [math]::Round($timings.predicted_per_second, 1)
  }
  Write-Host ("   " + ($chat | ConvertTo-Json -Compress))
} finally {
  if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Milliseconds 500
}

# ---- 4. llama-bench ----
$bench = $null
if (-not $SkipBench -and (Test-Path $benchExe)) {
  Write-Host "-- 4/4 llama-bench (pp512, tg128, 3 reps)"
  $bargs = @("-m", $Model, "-p", "512", "-n", "128", "-r", "3", "-o", "json")
  if ($CpuOnly) { $bargs += @("-ngl", "0") }
  $rows = (& $benchExe @bargs 2>$null | Out-String) | ConvertFrom-Json
  $bench = [ordered]@{}
  foreach ($r in $rows) {
    $key = if ($r.n_prompt -gt 0) { "pp$($r.n_prompt)" } else { "tg$($r.n_gen)" }
    $bench[$key] = [ordered]@{ avg_ts = [math]::Round($r.avg_ts, 1); stddev_ts = [math]::Round($r.stddev_ts, 2) }
  }
  $bench.threads = $rows[0].n_threads; $bench.n_gpu_layers = $rows[0].n_gpu_layers
  Write-Host ("   " + ($bench | ConvertTo-Json -Compress -Depth 4))
} else { Write-Host "-- 4/4 llama-bench skipped" }

# ---- report ----
function Fmt($v, [int]$d = 1) { if ($null -eq $v) { "n/a" } else { ([double]$v).ToString("F$d", [System.Globalization.CultureInfo]::InvariantCulture) } }
$tg = if ($bench -and $bench.Contains("tg128")) { $bench["tg128"].avg_ts } else { $null }
$pp = if ($bench -and $bench.Contains("pp512")) { $bench["pp512"].avg_ts } else { $null }
$gateTok = if ($chat.Contains("gen_tok_s")) { $chat.gen_tok_s } else { $tg }
$result = [ordered]@{
  label = $Label; cpu = $cpu; ram_gib = $ramGiB; os = $osVer; arch = $arch; backend = $backend; engine = $engineVer
  model = (Split-Path $Model -Leaf); model_bytes = $modelBytes; model_device = $device; ctx_size = $Ctx
  read = $read; load = $health; chat = $chat; llama_bench = $bench
  gate1 = [ordered]@{ load_under_30s = ($null -ne $readyS -and $readyS -lt 30); tok_s_8_plus = ($null -ne $gateTok -and $gateTok -ge 8) }
}
$row = "| $Label | $cpu, $ramGiB GiB | $osVer | $backend | $(Fmt $read.mb_per_s 0) ($($read.cache)) | $(Fmt $readyS 1) (unknown) | $(Fmt $chat.ttft_s 2) | $(Fmt $chat.gen_tok_s) | $(Fmt $pp) | $(Fmt $tg) |"

Write-Host ""
Write-Output "| Machine | CPU, RAM | OS | Engine | Read MB/s (cache) | Load s (cache) | TTFT s | Chat tok/s | pp512 t/s | tg128 t/s |"
Write-Output "|---|---|---|---|---|---|---|---|---|---|"
Write-Output $row
Write-Output ""
$json = $result | ConvertTo-Json -Depth 6
Write-Output $json
if ($JsonOut) { Set-Content -Path $JsonOut -Value $json -Encoding UTF8 }
Remove-Item $log, "$log.out" -ErrorAction SilentlyContinue
