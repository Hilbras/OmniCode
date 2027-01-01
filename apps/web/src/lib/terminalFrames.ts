// Terminal binary frames over /ws (spec 0054b R13), mirroring
// crates/daemon/src/routes/ws_terminal.rs:
//   [kind: u8][id_len: u8][terminal id][payload]
// server -> client 0x01 output (seq u64 BE, bytes), 0x02 EOF,
// 0x03 exit (code i32 BE, i32::MIN = none), 0x04 resized (rows/cols u16 BE);
// client -> server 0x10 input (bytes), 0x11 resize (rows/cols u16 BE).

export const KIND_OUTPUT = 0x01;
export const KIND_EOF = 0x02;
export const KIND_EXIT = 0x03;
export const KIND_RESIZED = 0x04;
export const KIND_INPUT = 0x10;
export const KIND_RESIZE = 0x11;

function encode(kind: number, terminalId: string, tail: Uint8Array): Uint8Array {
  const id = new TextEncoder().encode(terminalId).slice(0, 255);
  const out = new Uint8Array(2 + id.length + tail.length);
  out[0] = kind;
  out[1] = id.length;
  out.set(id, 2);
  out.set(tail, 2 + id.length);
  return out;
}

export function encodeInput(terminalId: string, data: string | Uint8Array): Uint8Array {
  const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
  return encode(KIND_INPUT, terminalId, bytes);
}

export function encodeResize(terminalId: string, rows: number, cols: number): Uint8Array {
  const tail = new Uint8Array(4);
  new DataView(tail.buffer).setUint16(0, rows);
  new DataView(tail.buffer).setUint16(2, cols);
  return encode(KIND_RESIZE, terminalId, tail);
}

export type TerminalFrame =
  | { kind: 'output'; terminalId: string; seq: number; data: Uint8Array }
  | { kind: 'eof'; terminalId: string }
  | { kind: 'exit'; terminalId: string; code?: number }
  | { kind: 'resized'; terminalId: string; rows: number; cols: number };

/** Decode one server binary frame; `null` when it is not a terminal frame. */
export function decodeTerminalFrame(bytes: Uint8Array): TerminalFrame | null {
  if (bytes.length < 2) return null;
  const kind = bytes[0];
  const idLength = bytes[1] ?? 0;
  if (bytes.length < 2 + idLength) return null;
  const terminalId = new TextDecoder().decode(bytes.subarray(2, 2 + idLength));
  const payload = bytes.subarray(2 + idLength);
  if (kind === KIND_OUTPUT) {
    if (payload.length < 8) return null;
    const seq = Number(new DataView(payload.buffer, payload.byteOffset, 8).getBigUint64(0));
    return { kind: 'output', terminalId, seq, data: payload.subarray(8) };
  }
  if (kind === KIND_EOF) return { kind: 'eof', terminalId };
  if (kind === KIND_EXIT) {
    if (payload.length < 4) return null;
    const raw = new DataView(payload.buffer, payload.byteOffset, 4).getInt32(0);
    return { kind: 'exit', terminalId, code: raw === -2147483648 ? undefined : raw };
  }
  if (kind === KIND_RESIZED) {
    if (payload.length < 4) return null;
    const view = new DataView(payload.buffer, payload.byteOffset, 4);
    return { kind: 'resized', terminalId, rows: view.getUint16(0), cols: view.getUint16(2) };
  }
  return null;
}
