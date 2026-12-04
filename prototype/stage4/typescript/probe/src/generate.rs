//! Sources of a given number of lines for the timings: blocks like the code of a plugin (types,
//! a class, async functions, arrows), only syntax that can be erased, so every variant takes them.

const BLOCK: &str = r#"// block {i}
export interface Item{i} {
  readonly id: string;
  label: string;
  detail?: string;
  count: number;
}

type Kind{i} = "file" | "folder" | { custom: string };

export class Store{i}<T extends Item{i}> {
  private items: Map<string, T> = new Map();
  #hits = 0;

  add(item: T): this {
    this.items.set(item.id, item);
    return this;
  }

  find(id: string): T | undefined {
    this.#hits++;
    return this.items.get(id) as T | undefined;
  }
}

export async function load{i}(store: Store{i}<Item{i}>, ids: readonly string[], kind: Kind{i} = "file"): Promise<Item{i}[]> {
  const found: Item{i}[] = [];
  for (const id of ids) {
    const item = store.find(id)!;
    if (item !== undefined && kind !== "folder") found.push(item satisfies Item{i});
  }
  await Promise.resolve();
  return found.filter((x): x is Item{i} => x.count > 0).map((x) => ({ ...x, label: `${x.label} (${x.count})` }));
}
"#;

/// About `lines` lines: whole blocks, then comment lines up to the number.
pub fn source(lines: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    let block_lines = BLOCK.lines().count() + 1;
    let mut i = 0;
    while count + block_lines <= lines {
        out.push_str(&BLOCK.replace("{i}", &i.to_string()));
        out.push('\n');
        count += block_lines;
        i += 1;
    }
    while count < lines {
        out.push_str("// padding\n");
        count += 1;
    }
    out
}
