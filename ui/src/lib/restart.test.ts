import { describe, expect, it } from 'vitest';
import { launcherName, restartHint } from './restart';

describe('launcherName', () => {
  it('names the launcher for each OS', () => {
    expect(launcherName('windows')).toBe('Start Prep Stick.exe');
    expect(launcherName('macos')).toBe('Prep Stick');
    expect(launcherName('linux')).toBe('start-linux.sh');
  });

  it('guesses from the browser when the server never answered', () => {
    expect(launcherName(null, 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)')).toBe('Start Prep Stick.exe');
    expect(launcherName(undefined, 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)')).toBe('Prep Stick');
    expect(launcherName(null, '')).toBe('the Prep Stick launcher');
  });
});

describe('restartHint', () => {
  it('says to double-click the launcher and that this tab will not reconnect', () => {
    const hint = restartHint('macos');
    expect(hint).toContain('double-click Prep Stick');
    expect(hint).toContain('this tab will not reconnect');
  });

  it('tells a phone to start it on the computer', () => {
    const hint = restartHint('macos', { phone: true });
    expect(hint).toContain('on the computer');
    expect(hint).not.toContain('double-click');
  });
});
