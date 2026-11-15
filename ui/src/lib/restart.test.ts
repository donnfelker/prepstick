import { describe, expect, it } from 'vitest';
import { launcherName, restartHint, restartStepList, restartSteps, tabWarning } from './restart';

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

describe('restart text', () => {
  it('says to double-click the launcher', () => {
    expect(restartSteps('macos')).toBe('Open the stick and double-click Prep Stick.');
  });

  it('warns that this tab will not work again', () => {
    expect(tabWarning()).toContain('opens in a new tab');
    expect(tabWarning()).toContain('This tab will not work again.');
  });

  it('tells a phone to start it on the computer and open the new address', () => {
    expect(restartSteps('macos', { phone: true })).toContain('on the computer');
    expect(tabWarning({ phone: true })).toContain('new address');
  });

  it('joins both for one-line errors', () => {
    const hint = restartHint('windows');
    expect(hint).toContain('double-click Start Prep Stick.exe');
    expect(hint).toContain('This tab will not work again.');
  });
});

describe('restartStepList', () => {
  it('lists three steps, double-click first', () => {
    const steps = restartStepList('linux');
    expect(steps).toHaveLength(3);
    expect(steps[0].detail).toBe('Double-click start-linux.sh.');
    expect(steps[2].detail).toBe('This tab will not reconnect.');
  });

  it('starts a phone on the computer', () => {
    expect(restartStepList('macos', { phone: true })[0].action).toBe('On the computer');
  });
});
