const SECRET_PATTERNS: ReadonlyArray<readonly [RegExp, string]> = [
  [/Bearer\s+[A-Za-z0-9._~+/=-]{8,}/gi, 'Bearer [redacted]'],
  [/\bsk-[A-Za-z0-9_-]{10,}\b/g, 'sk-[redacted]'],
  [/\bgh[pousr]_[A-Za-z0-9]{20,}\b/g, 'gh-[redacted]'],
  [/\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b/g, '[redacted-jwt]'],
  [/(["']?(?:token|password|secret|api[_-]?key)["']?\s*[:=]\s*["']?)[^\s"',}]{6,}/gi, '$1[redacted]'],
];

export function redactLogText(text: string): string {
  let result = text;
  for (const [pattern, replacement] of SECRET_PATTERNS) {
    result = result.replace(pattern, replacement);
  }
  return result;
}
