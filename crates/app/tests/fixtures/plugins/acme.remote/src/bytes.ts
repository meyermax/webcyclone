// UTF-8 by hand: the engine of plugins has no TextEncoder and no TextDecoder.

export function toBytes(text: string): Uint8Array {
  const bytes: number[] = [];
  for (const character of text) {
    const code = character.codePointAt(0) ?? 0;
    if (code < 0x80) {
      bytes.push(code);
    } else if (code < 0x800) {
      bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    } else if (code < 0x10000) {
      bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    } else {
      bytes.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 0x3f), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    }
  }
  return Uint8Array.from(bytes);
}

/** Every byte that was written, so that no letter is cut between two parts. */
export function toText(parts: readonly Uint8Array[]): string {
  const bytes = parts.flatMap((part) => [...part]);
  let text = "";
  for (let at = 0; at < bytes.length; ) {
    const first = bytes[at] ?? 0;
    const more = first < 0x80 ? 0 : first < 0xe0 ? 1 : first < 0xf0 ? 2 : 3;
    let code = more === 0 ? first : first & (0x3f >> more);
    for (const byte of bytes.slice(at + 1, at + 1 + more)) {
      code = (code << 6) | (byte & 0x3f);
    }
    text += String.fromCodePoint(code);
    at += 1 + more;
  }
  return text;
}
