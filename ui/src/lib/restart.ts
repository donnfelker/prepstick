// How to start Prep Stick again, in words for the user's OS.

/** The launcher's name on the stick (see packaging/README.txt). */
export function launcherName(os: string | null | undefined, userAgent = ''): string {
  const o = (os ?? guessOs(userAgent)).toLowerCase();
  if (o === 'windows') return 'Start Prep Stick.exe';
  if (o === 'linux') return 'start-linux.sh';
  if (o === 'macos') return 'Prep Stick';
  return 'the Prep Stick launcher';
}

function guessOs(ua: string): string {
  if (/Windows/i.test(ua)) return 'windows';
  if (/Mac OS X|Macintosh/i.test(ua)) return 'macos';
  if (/Linux|X11/i.test(ua)) return 'linux';
  return '';
}

export interface RestartOpts {
  phone?: boolean;
  userAgent?: string;
}

/** The start-again step. A phone can't start it: the computer has to. */
export function restartSteps(os: string | null | undefined, opts: RestartOpts = {}): string {
  if (opts.phone) return 'Start Prep Stick again on the computer and turn on phone access.';
  return `Open the stick and double-click ${launcherName(os, opts.userAgent)}.`;
}

/** The old page keeps its address and access code, so it never comes back. */
export function tabWarning(opts: RestartOpts = {}): string {
  if (opts.phone) {
    return 'When Prep Stick starts again, it has a new address. Open the new address on this phone. This page will not work again.';
  }
  return 'When Prep Stick starts again, it opens in a new tab. Use the new tab and close this one. This tab will not work again.';
}

export interface RestartStep {
  action: string;
  detail: string;
}

/** The numbered steps on the stopped screen (Field Kit, Signal.dc.html). */
export function restartStepList(os: string | null | undefined, opts: RestartOpts = {}): RestartStep[] {
  if (opts.phone) {
    return [
      { action: 'On the computer', detail: 'Start Prep Stick again and turn on phone access.' },
      { action: 'Open the new address', detail: 'Prep Stick has a new address after a restart.' },
      { action: 'Close this page', detail: 'This page will not reconnect.' },
    ];
  }
  return [
    { action: 'Open the stick', detail: `Double-click ${launcherName(os, opts.userAgent)}.` },
    { action: 'Use the new tab', detail: 'Prep Stick opens in a new browser tab.' },
    { action: 'Close this tab', detail: 'This tab will not reconnect.' },
  ];
}

/** One line for places with no room for the panel (chat errors). */
export function restartHint(os: string | null | undefined, opts: RestartOpts = {}): string {
  return `To use Prep Stick again: ${restartSteps(os, opts)} ${tabWarning(opts)}`;
}
