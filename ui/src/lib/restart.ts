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

/** Steps to start again. A phone can't start it: the computer has to. */
export function restartHint(os: string | null | undefined, opts: { phone?: boolean; userAgent?: string } = {}): string {
  if (opts.phone) {
    return 'To use Prep Stick again, start it on the computer and turn on phone access. Then open the new address on this phone.';
  }
  return `To use Prep Stick again, open the stick and double-click ${launcherName(os, opts.userAgent)}. A new tab opens; this tab will not reconnect.`;
}
