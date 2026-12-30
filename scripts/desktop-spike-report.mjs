#!/usr/bin/env node
// Desktop stack spike (spec 0032A) metrics harness.
//
// Runs each candidate demo with `--report <json>`, measures external cold start
// (spawn -> `READY <ms>` line), reads the final metrics JSON, and prints a
// markdown table (or --json). No production code imports the spike demos.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';

const args = process.argv.slice(2);
const valueOf = (flag) => {
  const i = args.indexOf(flag);
  return i >= 0 ? args[i + 1] : undefined;
};
const has = (flag) => args.includes(flag);
const timeoutMs = Number(valueOf('--timeout-ms') ?? 30000);
const jsonOut = valueOf('--out');
const root = new URL('..', import.meta.url).pathname;
const spikeDir = join(root, 'apps', 'desktop-spike');

const candidates = [
  { name: 'egui', license: 'MIT OR Apache-2.0', a11y: 'AccessKit (egui-winit)', env: 'SPIKE_EGUI_BIN', flag: '--egui', dir: 'egui-demo', bin: 'egui-demo' },
  { name: 'gpui', license: 'Apache-2.0', a11y: 'AccessKit (gpui_platform_linux)', env: 'SPIKE_GPUI_BIN', flag: '--gpui', dir: 'gpui-demo', bin: 'gpui-demo' },
  { name: 'rune', license: 'MIT', a11y: 'rune-a11y owned tree + native adapters', env: 'SPIKE_RUNE_BIN', flag: '--rune', dir: 'rune-demo', bin: 'rune-demo' },
];

function resolveBin(c) {
  const explicit = valueOf(c.flag) ?? process.env[c.env];
  if (explicit) return explicit;
  const local = join(spikeDir, c.dir, 'target', 'release', c.bin);
  if (existsSync(local)) return local;
  return null;
}

function strippedBytes(path) {
  const dir = mkdtempSync(join(tmpdir(), 'spike-strip-'));
  try {
    const out = join(dir, 'bin');
    const res = spawnSync('strip', ['-o', out, path], { stdio: 'ignore' });
    return res.status === 0 && existsSync(out) ? statSync(out).size : null;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function runOne(c) {
  const bin = resolveBin(c);
  if (!bin) {
    return Promise.resolve({ backend: c.name, error: `binary not found (pass ${c.flag} PATH)` });
  }
  const dir = mkdtempSync(join(tmpdir(), 'spike-report-'));
  const reportPath = join(dir, 'metrics.json');
  const t0 = performance.now();
  return new Promise((resolve) => {
    const child = spawn(bin, ['--report', reportPath], {
      env: process.env,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    let coldWallMs = null;
    let killed = false;
    const timer = setTimeout(() => {
      killed = true;
      child.kill('SIGKILL');
    }, timeoutMs);
    child.stdout.on('data', (chunk) => {
      stdout += chunk.toString();
      if (coldWallMs === null) {
        const m = stdout.match(/(?:^|\n)READY\s+([0-9.]+)/);
        if (m) coldWallMs = performance.now() - t0;
      }
    });
    child.stderr.on('data', (chunk) => {
      stderr += chunk.toString();
    });
    child.on('error', (err) => {
      clearTimeout(timer);
      rmSync(dir, { recursive: true, force: true });
      resolve({ backend: c.name, error: err.message });
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      const totalWallMs = performance.now() - t0;
      let metrics = null;
      let error = null;
      if (killed) error = `timeout after ${timeoutMs} ms`;
      else if (code !== 0) error = `exit code ${code}`;
      if (existsSync(reportPath)) {
        try {
          metrics = JSON.parse(readFileSync(reportPath, 'utf8'));
        } catch (e) {
          error = error ?? `bad metrics JSON: ${e.message}`;
        }
      } else {
        error = error ?? 'no metrics JSON written';
      }
      rmSync(dir, { recursive: true, force: true });
      if (!metrics) {
        resolve({
          backend: c.name,
          error,
          binary: bin,
          stderr: stderr.trim().split('\n').slice(-4).join('\n'),
          total_wall_ms: Number(totalWallMs.toFixed(1)),
        });
        return;
      }
      const bytes = statSync(bin).size;
      const stripped = strippedBytes(bin);
      resolve({
        ...metrics,
        backend: c.name,
        license: c.license,
        a11y: c.a11y,
        cold_start_ms: Number((coldWallMs ?? 0).toFixed(2)),
        first_frame_ms: Number(Number(metrics.first_frame_ms).toFixed(2)),
        total_wall_ms: Number(totalWallMs.toFixed(1)),
        binary_bytes: bytes,
        stripped_bytes: stripped,
        binary_mb: Number((bytes / (1024 * 1024)).toFixed(2)),
        stripped_mb: stripped === null ? null : Number((stripped / (1024 * 1024)).toFixed(2)),
        selected_row: metrics.selected_row,
        input_ok: typeof metrics.input_text === 'string' && metrics.input_text.length > 0,
        markdown_chunks: metrics.markdown_chunks,
        image_loaded: metrics.image_loaded,
        error,
      });
    });
  });
}

const results = [];
for (const c of candidates) results.push(await runOne(c));

function fmt(n, digits = 1) {
  return n === null || n === undefined || Number.isNaN(Number(n)) ? '—' : Number(n).toFixed(digits);
}
function mb(kb) {
  return fmt(kb / 1024, 1);
}

if (has('--json')) {
  console.log(JSON.stringify(results, null, 2));
} else {
  console.log('| Backend | License | Cold start (wall ms) | First frame (ms) | Idle RssAnon (MB) | Active RssAnon (MB) | Idle VmRSS (MB) | Active VmRSS (MB) | Scroll fps | Frames | Binary (MB) | Stripped (MB) |');
  console.log('|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|');
  for (const r of results) {
    if (r.error && r.idle_rss_anon_kb === undefined) {
      console.log(`| ${r.backend} | — | — | — | — | — | — | — | — | — | — | — |`);
      console.error(`[${r.backend}] ${r.error}${r.stderr ? `: ${r.stderr}` : ''}`);
      continue;
    }
    console.log(
      `| ${r.backend} | ${r.license} | ${fmt(r.cold_start_ms)} | ${fmt(r.first_frame_ms)} | ${mb(r.idle_rss_anon_kb)} | ${mb(r.active_rss_anon_kb)} | ${mb(r.idle_vm_rss_kb)} | ${mb(r.active_vm_rss_kb)} | ${fmt(r.scroll_fps, 1)} | ${r.scroll_frames} | ${fmt(r.binary_mb, 2)} | ${r.stripped_mb === null ? '—' : fmt(r.stripped_mb, 2)} |`,
    );
    if (r.error) console.error(`[${r.backend}] warning: ${r.error}`);
  }
  console.log('\nSanity: ' + results.map((r) => `${r.backend}=${r.error ? 'ERR' : r.selected_row === 123 && r.markdown_chunks > 3 && r.input_ok && r.image_loaded ? 'ok' : 'partial'}`).join(', '));
}

if (jsonOut) {
  const { writeFileSync } = await import('node:fs');
  writeFileSync(jsonOut, JSON.stringify(results, null, 2));
}
if (results.some((r) => r.error)) process.exitCode = 1;
