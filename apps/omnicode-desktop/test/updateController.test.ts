import { EventEmitter } from 'node:events';

import { describe, expect, it, vi } from 'vitest';

import type { UpdateStatus } from '../src/shared/desktop';
import {
  notesFromUpdateInfo,
  startAutoUpdater,
  type StartAutoUpdaterDeps,
  type UpdaterLike,
} from '../src/main/update/updateController';

class FakeUpdater extends EventEmitter {
  autoDownload = false;
  autoInstallOnAppQuit = false;
  allowPrerelease = false;
  allowDowngrade = true;
  private _channel = '';
  get channel(): string {
    return this._channel;
  }
  set channel(value: string) {
    this._channel = value;
    this.allowDowngrade = true;
  }
  isUpdateSupported = vi.fn((_info: unknown) => true);
  isUserWithinRollout: UpdaterLike['isUserWithinRollout'];
  setFeedURL = vi.fn();
  checkForUpdates = vi.fn(async (): Promise<unknown> => null);
  downloadUpdate = vi.fn(async (): Promise<unknown> => undefined);
  quitAndInstall = vi.fn();
}

interface Harness {
  readonly fake: FakeUpdater;
  readonly statuses: UpdateStatus[];
  readonly controller: NonNullable<ReturnType<typeof startAutoUpdater>>;
}

function harness(overrides: Partial<StartAutoUpdaterDeps> = {}): Harness {
  const fake = new FakeUpdater();
  const statuses: UpdateStatus[] = [];
  const controller = startAutoUpdater({
    updater: fake as unknown as UpdaterLike,
    send: (status) => statuses.push(status),
    isPackaged: true,
    version: '1.0.0',
    channel: 'latest',
    deviceId: () => 'device-a',
    initialDelayMs: 3_600_000,
    intervalMs: 3_600_000,
    ...overrides,
  });
  if (controller === null) throw new Error('updater was not created');
  return { fake, statuses, controller };
}

describe('startAutoUpdater', () => {
  it('is disabled outside a packaged build', () => {
    const fake = new FakeUpdater();
    expect(
      startAutoUpdater({
        updater: fake as unknown as UpdaterLike,
        send: () => {},
        isPackaged: false,
        version: '1.0.0',
        channel: 'latest',
        deviceId: () => 'device-a',
      }),
    ).toBeNull();
  });

  it('configures channel, feed, prerelease, and auto-install policy', () => {
    const { fake } = harness({
      channel: 'canary',
      feed: { url: 'https://updates.example.com/desktop/', channel: 'canary' },
    });

    expect(fake.autoDownload).toBe(false);
    expect(fake.autoInstallOnAppQuit).toBe(true);
    expect(fake.allowDowngrade).toBe(false);
    expect(fake.allowPrerelease).toBe(true);
    expect(fake.channel).toBe('canary');
    expect(fake.setFeedURL).toHaveBeenCalledWith({
      provider: 'generic',
      url: 'https://updates.example.com/desktop/',
      channel: 'canary',
    });
  });

  it('gates updates to the running channel', () => {
    const fake = new FakeUpdater();
    const controller = startAutoUpdater({
      updater: fake as unknown as UpdaterLike,
      send: () => {},
      isPackaged: true,
      version: '1.0.0',
      channel: 'latest',
      deviceId: () => 'device-a',
      initialDelayMs: 3_600_000,
      intervalMs: 3_600_000,
    });
    controller?.stop();

    expect(fake.isUpdateSupported?.({ version: '2.0.0' })).toBe(true);
    expect(fake.isUpdateSupported?.({ version: '2.0.0-canary.1' })).toBe(false);
    expect(fake.isUpdateSupported?.({ version: '2.0.0-preview.1' })).toBe(false);
  });

  it('drives the status machine from updater events', () => {
    const { fake, statuses } = harness();

    fake.emit('update-available', {
      version: '2.0.0',
      releaseDate: '2026-06-12T00:00:00.000Z',
      releaseNotes: 'Fixes and improvements',
    });
    expect(statuses.at(-1)).toMatchObject({
      state: 'available',
      version: '2.0.0',
      releaseDate: '2026-06-12T00:00:00.000Z',
      releaseNotes: { en: 'Fixes and improvements' },
    });

    fake.emit('download-progress', {
      percent: 42.6,
      transferred: 49_000_000,
      total: 115_090_600,
      bytesPerSecond: 3_400_000,
    });
    expect(statuses.at(-1)).toMatchObject({
      state: 'downloading',
      percent: 43,
      transferred: 49_000_000,
      total: 115_090_600,
      bytesPerSecond: 3_400_000,
    });

    fake.emit('update-downloaded', { version: '2.0.0' });
    expect(statuses.at(-1)).toMatchObject({ state: 'downloaded', version: '2.0.0' });

    fake.emit('update-not-available');
    expect(statuses.at(-1)?.state).toBe('downloaded');
  });

  it('surfaces a download error only while downloading', () => {
    const { fake, statuses } = harness();

    fake.emit('error', new Error('background check failed'));
    expect(statuses).toHaveLength(0);

    fake.emit('update-available', { version: '2.0.0' });
    fake.emit('download-progress', { percent: 10 });
    fake.emit('error', new Error('network down'));
    expect(statuses.at(-1)).toMatchObject({ state: 'error', message: 'network down' });
  });

  it('resolves a manual check from updater events', async () => {
    const { fake, controller } = harness();
    fake.checkForUpdates.mockImplementation(async () => {
      fake.emit('update-available', { version: '2.0.0' });
      return null;
    });
    await expect(controller.check()).resolves.toEqual({ outcome: 'available', version: '2.0.0' });

    fake.checkForUpdates.mockImplementation(async () => {
      fake.emit('update-not-available');
      return null;
    });
    await expect(controller.check()).resolves.toEqual({ outcome: 'latest' });

    fake.checkForUpdates.mockImplementation(async () => {
      fake.emit('error', new Error('offline'));
      return null;
    });
    await expect(controller.check()).resolves.toEqual({ outcome: 'error', message: 'offline' });
  });

  it('reports unsupported when the platform updater is inactive', async () => {
    const { fake, controller } = harness();
    fake.checkForUpdates.mockResolvedValue(null);
    await expect(controller.check()).resolves.toEqual({ outcome: 'unsupported' });
  });

  it('treats a missing channel manifest as no published update', async () => {
    const { fake, controller } = harness();
    const missing = new Error(
      'HttpError: 404 Not found\n\nmethod: GET url: https://updates.example.com/latest-linux.yml',
    );
    fake.checkForUpdates.mockImplementation(async () => {
      fake.emit('error', missing);
      return null;
    });
    await expect(controller.check()).resolves.toEqual({ outcome: 'latest' });

    fake.checkForUpdates.mockImplementation(async () => {
      throw new Error(
        'HttpError: 404 Not found\n\nmethod: GET url: https://updates.example.com/latest-linux.yml',
      );
    });
    await expect(controller.check()).resolves.toEqual({ outcome: 'latest' });
  });

  it('keeps other 404 failures as errors', async () => {
    const { fake, controller } = harness();
    fake.checkForUpdates.mockImplementation(async () => {
      fake.emit(
        'error',
        new Error(
          'HttpError: 404 Not found\n\nmethod: GET url: https://updates.example.com/OmniCode-0.2.0.AppImage',
        ),
      );
      return null;
    });
    await expect(controller.check()).resolves.toEqual({
      outcome: 'error',
      message: expect.stringContaining('404'),
    });
  });

  it('serializes checks instead of running them concurrently', async () => {
    const { fake, controller } = harness();
    let active = 0;
    let peak = 0;
    const releases: Array<() => void> = [];
    let calls = 0;
    let firstStarted: () => void = () => {};
    const started = new Promise<void>((resolve) => {
      firstStarted = resolve;
    });
    let secondStarted: () => void = () => {};
    const second = new Promise<void>((resolve) => {
      secondStarted = resolve;
    });
    fake.checkForUpdates.mockImplementation(() => {
      active += 1;
      calls += 1;
      peak = Math.max(peak, active);
      if (calls === 1) firstStarted();
      if (calls === 2) secondStarted();
      return new Promise<unknown>((resolve) => {
        releases.push(() => {
          active -= 1;
          fake.emit('update-not-available');
          resolve(null);
        });
      });
    });

    const firstCheck = controller.check();
    const secondCheck = controller.check();
    await started;
    expect(fake.checkForUpdates).toHaveBeenCalledTimes(1);

    releases.shift()?.();
    await expect(firstCheck).resolves.toEqual({ outcome: 'latest' });
    await second;
    expect(fake.checkForUpdates).toHaveBeenCalledTimes(2);

    releases.shift()?.();
    await expect(secondCheck).resolves.toEqual({ outcome: 'latest' });
    expect(peak).toBe(1);
  });

  it('does not double-start an automatic download', () => {
    const { fake, controller } = harness({ autoDownload: true });

    fake.emit('update-available', { version: '2.0.0' });
    controller.download();

    expect(fake.downloadUpdate).not.toHaveBeenCalled();
  });

  it('downloads on demand when auto-download is off', () => {
    const { fake, controller } = harness({ autoDownload: false });

    fake.emit('update-available', { version: '2.0.0' });
    controller.download();

    expect(fake.downloadUpdate).toHaveBeenCalledTimes(1);
  });

  it('installs only after a download and when confirmed', async () => {
    const { fake, controller } = harness();

    await controller.install();
    expect(fake.quitAndInstall).not.toHaveBeenCalled();

    fake.emit('update-available', { version: '2.0.0' });
    fake.emit('update-downloaded', { version: '2.0.0' });
    await controller.install();
    expect(fake.quitAndInstall).toHaveBeenCalledWith(true, true);

    const declined = harness({ installConfirmed: async () => false });
    declined.fake.emit('update-available', { version: '2.0.0' });
    declined.fake.emit('update-downloaded', { version: '2.0.0' });
    await declined.controller.install();
    expect(declined.fake.quitAndInstall).not.toHaveBeenCalled();
  });

  it('honors rollout for automatic checks and bypasses it for manual checks', async () => {
    const publishedAt = '2026-06-12T00:00:00.000Z';
    const rollout = [{ percent: 100, delaySeconds: 3_600 }];
    const before = new Date(Date.parse(publishedAt) + 60_000);
    const after = new Date(Date.parse(publishedAt) + 3_600_000);
    const { fake, controller } = harness({
      now: () => before,
      deviceId: () => 'fixed-device',
    });
    const hook = fake.isUserWithinRollout;
    expect(hook).toBeTypeOf('function');
    expect(hook?.({ version: '2.0.0', publishedAt, rollout })).toBe(false);

    const eligible = harness({
      now: () => after,
      deviceId: () => 'fixed-device',
    });
    expect(eligible.fake.isUserWithinRollout?.({ version: '2.0.0', publishedAt, rollout })).toBe(
      true,
    );

    fake.checkForUpdates.mockImplementation(async () => {
      fake.emit('update-available', { version: '2.0.0' });
      return null;
    });
    await controller.check();
    expect(fake.isUserWithinRollout?.({ version: '2.0.0', publishedAt, rollout })).toBe(true);
  });

  it('normalizes release notes from strings and note lists', () => {
    expect(notesFromUpdateInfo(' hello ')).toEqual({ en: 'hello' });
    expect(
      notesFromUpdateInfo([
        { version: '2.0.0', note: 'First' },
        { version: '2.0.0', note: 'Second' },
      ]),
    ).toEqual({ en: 'First\n\nSecond' });
    expect(notesFromUpdateInfo(undefined)).toBeUndefined();
    expect(notesFromUpdateInfo([])).toBeUndefined();
  });
});
