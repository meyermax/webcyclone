//! `TextEncoder` and `TextDecoder` of the plugin (docs/decisions/0216, section 5): what a program reads and writes is
//! bytes, and a letter may be cut between two parts of them. Only UTF-8, as the standard of the web has them.
//!
//! The bytes go through strings of one character a byte: reading the memory of an array directly is `unsafe` in rquickjs,
//! and byte by byte takes long.

use rquickjs::{Array, Ctx, Function, IntoJs as _, Object, TypedArray, Value};

const CLASSES: &str = r#"
((encoded, decoded) => {
  const PART = 1024;
  const binary = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at += PART) {
      text += String.fromCharCode.apply(null, bytes.subarray(at, at + PART));
    }
    return text;
  };
  const bytesOf = (input) => {
    if (input === undefined) return new Uint8Array(0);
    if (input instanceof ArrayBuffer) return new Uint8Array(input);
    if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
    throw new TypeError("expected bytes: a Uint8Array, another view or an ArrayBuffer");
  };
  class TextEncoder {
    get encoding() { return "utf-8"; }
    encode(text = "") { return encoded(String(text).toWellFormed()); }
  }
  class TextDecoder {
    #fatal;
    #ignoreBOM;
    #left = "";
    #began = false;
    constructor(label = "utf-8", options = {}) {
      const name = String(label).trim().toLowerCase();
      if (name !== "utf-8" && name !== "utf8") {
        throw new RangeError(`the encoding ${name} is not here: only utf-8 is`);
      }
      this.#fatal = Boolean(options?.fatal);
      this.#ignoreBOM = Boolean(options?.ignoreBOM);
    }
    get encoding() { return "utf-8"; }
    get fatal() { return this.#fatal; }
    get ignoreBOM() { return this.#ignoreBOM; }
    decode(input, options = {}) {
      const goesOn = Boolean(options?.stream);
      const all = this.#left + binary(bytesOf(input));
      let [text, left, isBroken] = decoded(all, goesOn);
      this.#left = goesOn ? all.slice(all.length - left) : "";
      const isFirst = !this.#began;
      if (text !== "") this.#began = true;
      if (!goesOn) this.#began = false;
      if (isBroken && this.#fatal) {
        this.#left = "";
        this.#began = false;
        throw new TypeError("the bytes are not a text in UTF-8");
      }
      if (isFirst && !this.#ignoreBOM && text.charCodeAt(0) === 0xfeff) text = text.slice(1);
      return text;
    }
  }
  return { TextEncoder, TextDecoder };
})
"#;

/// The text in UTF-8.
fn encoded<'js>(ctx: Ctx<'js>, text: String) -> rquickjs::Result<TypedArray<'js, u8>> {
    TypedArray::new(ctx, text.into_bytes())
}

/// The text of the bytes, a character each: `[text, left, isBroken]`. `left` is how many bytes at the end begin a character
/// that is not whole, when more may come (`goes_on`); otherwise they are broken too.
fn decoded<'js>(ctx: Ctx<'js>, bytes: String, goes_on: bool) -> rquickjs::Result<Array<'js>> {
    // Every character is a byte: the caller made them so.
    let bytes: Vec<u8> = bytes.chars().map(|byte| byte as u8).collect();
    let (text, left, is_broken) = text_of(&bytes, goes_on);
    let answer = Array::new(ctx.clone())?;
    answer.set(0, text.into_js(&ctx)?)?;
    answer.set(1, left as u32)?;
    answer.set(2, is_broken)?;
    Ok(answer)
}

fn text_of(bytes: &[u8], goes_on: bool) -> (String, usize, bool) {
    let mut text = String::with_capacity(bytes.len());
    let mut rest = bytes;
    let mut is_broken = false;
    loop {
        let error = match std::str::from_utf8(rest) {
            Ok(whole) => {
                text.push_str(whole);
                return (text, 0, is_broken);
            }
            Err(error) => error,
        };
        let (valid, after) = rest.split_at(error.valid_up_to());
        // Checked a line above; the lossy way costs nothing for a text that is whole.
        text.push_str(&String::from_utf8_lossy(valid));
        match error.error_len() {
            Some(length) => {
                text.push('\u{FFFD}');
                is_broken = true;
                rest = &after[length..];
            }
            None if goes_on => return (text, after.len(), is_broken),
            None => {
                text.push('\u{FFFD}');
                return (text, 0, true);
            }
        }
    }
}

pub fn install(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let make: Function = ctx.eval(CLASSES)?;
    let encoded = Function::new(ctx.clone(), encoded)?;
    let decoded = Function::new(ctx.clone(), decoded)?;
    let classes: Object = make.call((encoded, decoded))?;
    for name in ["TextEncoder", "TextDecoder"] {
        ctx.globals().set(name, classes.get::<_, Value>(name)?)?;
    }
    Ok(())
}
