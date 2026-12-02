import { readFile } from 'node:fs/promises';

export async function readTokenFile(path: string): Promise<string | undefined> {
  try {
    const raw = await readFile(path, 'utf8');
    const token = raw.trim();
    return token === '' ? undefined : token;
  } catch {
    return undefined;
  }
}
