export interface WindowBounds {
  readonly x?: number;
  readonly y?: number;
  readonly width: number;
  readonly height: number;
}

export interface StoredWindowState {
  readonly bounds?: WindowBounds;
  readonly maximized?: boolean;
}

export interface WorkArea {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

const MIN_WIDTH = 720;
const MIN_HEIGHT = 480;

function finiteNumber(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

export function parseWindowState(raw: unknown): StoredWindowState {
  if (raw === null || typeof raw !== 'object') return { maximized: false };
  const record = raw as Record<string, unknown>;
  const rawBounds = record['bounds'];
  let bounds: WindowBounds | undefined;
  if (rawBounds !== null && typeof rawBounds === 'object') {
    const candidate = rawBounds as Record<string, unknown>;
    const width = finiteNumber(candidate['width']);
    const height = finiteNumber(candidate['height']);
    if (width !== undefined && height !== undefined && width > 0 && height > 0) {
      const x = finiteNumber(candidate['x']);
      const y = finiteNumber(candidate['y']);
      bounds = {
        width,
        height,
        ...(x === undefined ? {} : { x }),
        ...(y === undefined ? {} : { y }),
      };
    }
  }
  return { ...(bounds === undefined ? {} : { bounds }), maximized: record['maximized'] === true };
}

export function defaultBounds(workArea: WorkArea): WindowBounds {
  const width = Math.max(MIN_WIDTH, Math.round(workArea.width * 0.96));
  const height = Math.max(MIN_HEIGHT, Math.round(workArea.height * 0.94));
  return {
    width,
    height,
    x: workArea.x + Math.round((workArea.width - width) / 2),
    y: workArea.y + Math.round((workArea.height - height) / 2),
  };
}

function intersectsWorkArea(bounds: WindowBounds, workArea: WorkArea): boolean {
  const x = bounds.x ?? workArea.x;
  const y = bounds.y ?? workArea.y;
  return (
    x < workArea.x + workArea.width &&
    x + bounds.width > workArea.x &&
    y < workArea.y + workArea.height &&
    y + bounds.height > workArea.y
  );
}

export function restoreBounds(
  stored: WindowBounds | undefined,
  workArea: WorkArea,
): WindowBounds {
  if (stored === undefined) return defaultBounds(workArea);
  const width = Math.min(Math.max(stored.width, MIN_WIDTH), Math.max(workArea.width, MIN_WIDTH));
  const height = Math.min(Math.max(stored.height, MIN_HEIGHT), Math.max(workArea.height, MIN_HEIGHT));
  const candidate: WindowBounds = {
    width,
    height,
    ...(stored.x === undefined ? {} : { x: stored.x }),
    ...(stored.y === undefined ? {} : { y: stored.y }),
  };
  if (!intersectsWorkArea(candidate, workArea)) return defaultBounds(workArea);
  return candidate;
}
