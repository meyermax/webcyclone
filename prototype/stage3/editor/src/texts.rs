//! Texts for the measurements: a TypeScript file of any length and its changed copies. The same numbers every
//! run (xorshift), so the numbers of the report come back with the command of the report.

/// The same numbers every time.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        let mut state = self.0;
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.0 = state;
        state
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }
}

/// One line of the generated file: declarations, bodies, comments in Russian, blank lines between them.
fn line(number: usize) -> String {
    match number % 10 {
        0 => format!("export function compute{number}(value: number, name: string): number {{"),
        1 => format!("    // Считаем значение {number} для строки «{{name}}»"),
        2 => format!("    const total = value * {number} + name.length;"),
        3 => format!("    const label = `item-${{total}}-{number}`;"),
        4 => "    if (label.length > 80) {".to_owned(),
        5 => format!("        console.log(\"long label\", label, {number});"),
        6 => "    }".to_owned(),
        7 => "    return total;".to_owned(),
        8 => "}".to_owned(),
        _ => String::new(),
    }
}

/// A file of `lines` lines, each ended by `\n`.
pub fn typescript(lines: usize) -> String {
    let mut text = String::with_capacity(lines * 40);
    for number in 0..lines {
        text.push_str(&line(number));
        text.push('\n');
    }
    text
}

/// What one group of changes does to the lines it starts at.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Modified,
    Added,
    Deleted,
}

/// A change of the base: the group at a line of the base, of so many lines.
#[derive(Clone, Copy, Debug)]
pub struct Planned {
    pub line: usize,
    pub kind: Kind,
    pub count: usize,
}

/// `groups` changes spread evenly over the file: modified, added and deleted lines in turn, 1–4 lines each.
pub fn plan(lines: usize, groups: usize, seed: u64) -> Vec<Planned> {
    let mut random = Random::new(seed);
    let step = (lines / groups.max(1)).max(8);
    (0..groups)
        .map(|group| {
            let line = group * step + 2 + random.below(step.saturating_sub(6).max(1));
            let kind = match group % 3 {
                0 => Kind::Modified,
                1 => Kind::Added,
                _ => Kind::Deleted,
            };
            Planned {
                line: line.min(lines.saturating_sub(5)),
                kind,
                count: 1 + random.below(4),
            }
        })
        .collect()
}

/// The base with the planned changes. The plan is in the order of lines.
pub fn changed(base: &str, plan: &[Planned]) -> String {
    let lines: Vec<&str> = base.split_inclusive('\n').collect();
    let mut text = String::with_capacity(base.len() + plan.len() * 80);
    let mut next = 0;
    for (number, planned) in plan.iter().enumerate() {
        if planned.line < next {
            continue;
        }
        for line in &lines[next..planned.line] {
            text.push_str(line);
        }
        next = planned.line;
        match planned.kind {
            Kind::Modified => {
                for line in &lines[next..(next + planned.count).min(lines.len())] {
                    let line = line.trim_end_matches('\n');
                    text.push_str(&format!("{line} // изменено {number}\n"));
                }
                next = (next + planned.count).min(lines.len());
            }
            Kind::Added => {
                for added in 0..planned.count {
                    text.push_str(&format!("    const добавлено{number}_{added} = {added};\n"));
                }
            }
            Kind::Deleted => next = (next + planned.count).min(lines.len()),
        }
    }
    for line in &lines[next..] {
        text.push_str(line);
    }
    text
}

/// Every `every`-th line changed: a dense diff, whose patch is long.
pub fn dense(base: &str, every: usize) -> String {
    let mut text = String::with_capacity(base.len() * 2);
    for (number, line) in base.split_inclusive('\n').enumerate() {
        if number % every == 0 {
            let line = line.trim_end_matches('\n');
            text.push_str(&format!("{line} /* правка {number} */\n"));
            if number % (every * 3) == 0 {
                text.push_str(&format!("    // новая строка {number}\n"));
            }
        } else {
            text.push_str(line);
        }
    }
    text
}
