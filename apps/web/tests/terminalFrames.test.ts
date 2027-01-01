// Terminal binary frames must match the Rust codec byte for byte.

import { describe, expect, it } from 'vitest';
import {
  decodeTerminalFrame,
  encodeInput,
  encodeResize,
  KIND_EOF,
  KIND_OUTPUT,
} from '../src/lib/terminalFrames';

describe('terminal frames', () => {
  it('encodes input and resize with the documented layout', () => {
    const input = encodeInput('term-1', 'ls\n');
    expect(input[0]).toBe(0x10);
    expect(input[1]).toBe(6);
    expect(new TextDecoder().decode(input.subarray(2, 8))).toBe('term-1');
    expect(new TextDecoder().decode(input.subarray(8))).toBe('ls\n');

    const resize = encodeResize('t', 24, 80);
    expect(resize[0]).toBe(0x11);
    expect(resize[1]).toBe(1);
    expect(resize[2]).toBe('t'.charCodeAt(0));
    expect([resize[3], resize[4], resize[5], resize[6]]).toEqual([0, 24, 0, 80]);
  });

  it('decodes output, EOF, exit and resize frames', () => {
    const id = new TextEncoder().encode('term-1');
    const output = new Uint8Array(2 + id.length + 8 + 3);
    output[0] = KIND_OUTPUT;
    output[1] = id.length;
    output.set(id, 2);
    new DataView(output.buffer).setBigUint64(2 + id.length, 7n);
    output.set(new TextEncoder().encode('hi!'), 2 + id.length + 8);
    const decoded = decodeTerminalFrame(output);
    expect(decoded).toMatchObject({ kind: 'output', terminalId: 'term-1', seq: 7 });
    if (decoded?.kind === 'output') {
      expect(new TextDecoder().decode(decoded.data)).toBe('hi!');
    }

    const eof = new Uint8Array(2 + id.length);
    eof[0] = KIND_EOF;
    eof[1] = id.length;
    eof.set(id, 2);
    expect(decodeTerminalFrame(eof)).toEqual({ kind: 'eof', terminalId: 'term-1' });

    const exit = new Uint8Array(2 + id.length + 4);
    exit[0] = 0x03;
    exit[1] = id.length;
    exit.set(id, 2);
    new DataView(exit.buffer).setInt32(2 + id.length, 3);
    expect(decodeTerminalFrame(exit)).toMatchObject({ kind: 'exit', code: 3 });

    // i32::MIN means "no exit code".
    new DataView(exit.buffer).setInt32(2 + id.length, -2147483648);
    const noCode = decodeTerminalFrame(exit);
    expect(noCode).toMatchObject({ kind: 'exit' });
    expect(noCode && 'code' in noCode ? noCode.code : 'x').toBeUndefined();

    const resized = new Uint8Array(2 + 1 + 4);
    resized[0] = 0x04;
    resized[1] = 1;
    resized[2] = 't'.charCodeAt(0);
    new DataView(resized.buffer).setUint16(3, 40);
    new DataView(resized.buffer).setUint16(5, 120);
    expect(decodeTerminalFrame(resized)).toEqual({
      kind: 'resized',
      terminalId: 't',
      rows: 40,
      cols: 120,
    });
  });

  it('rejects truncated and unknown frames', () => {
    expect(decodeTerminalFrame(new Uint8Array())).toBeNull();
    expect(decodeTerminalFrame(new Uint8Array([0x01]))).toBeNull();
    expect(decodeTerminalFrame(new Uint8Array([0x01, 9, 0x61]))).toBeNull();
    expect(decodeTerminalFrame(new Uint8Array([0x7f, 1, 0x61]))).toBeNull();
  });
});
