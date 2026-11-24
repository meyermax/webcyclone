//! The memory of a process, as the system counts it.

use crate::conditions::output;

/// In bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    /// `phys_footprint`: what Activity Monitor shows.
    pub total: u64,
    /// Without the surfaces of the window and the memory of the graphics processor. How many surfaces a
    /// window has is up to the system, and one of them is 20 MiB, so this number is the steadier one.
    pub without_graphics: u64,
    /// The highest `phys_footprint` so far.
    pub peak: u64,
}

impl Memory {
    pub fn of(process: u32) -> Result<Self, String> {
        let process = process.to_string();
        let text = output("/usr/bin/footprint", &["-f", "bytes", "-p", &process])?;
        parse_footprint(&text)
    }
}

/// The report of the tool `footprint` of macOS about one process.
pub fn parse_footprint(text: &str) -> Result<Memory, String> {
    let bytes = |name: &str| {
        let line = text.lines().find_map(|line| line.trim().strip_prefix(name));
        let number = line.and_then(|line| line.trim().strip_suffix(" B"));
        let number = number.and_then(|number| number.parse::<u64>().ok());
        number.ok_or_else(|| format!("the tool footprint does not say `{name}`:\n{text}"))
    };
    let total = bytes("phys_footprint:")?;
    let peak = bytes("phys_footprint_peak:")?;

    // `41943040 B   0 B   0 B   6   IOSurface`: dirty, clean and reclaimable bytes, regions, category.
    let mut categories = 0;
    let mut graphics = 0;
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [dirty, "B", _, "B", _, "B", _, category @ ..] = words.as_slice() else {
            continue;
        };
        let Ok(dirty) = dirty.parse::<u64>() else {
            continue;
        };
        categories += 1;
        if category == ["IOSurface"] || category.last() == Some(&"(graphics)") {
            graphics += dirty;
        }
    }
    if categories == 0 {
        return Err(format!("the tool footprint lists no categories:\n{text}"));
    }
    Ok(Memory {
        total,
        without_graphics: total.saturating_sub(graphics),
        peak,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shortened report of macOS 26.2.
    const REPORT: &str = "\
======================================================================
webcyclone [91026]: 64-bit    Footprint: 75497472 B (16384 bytes per page)
======================================================================

      Dirty         Clean   Reclaimable    Regions    Category
        ---           ---           ---        ---    ---
 41943040 B           0 B           0 B          6    IOSurface
 15728640 B           0 B      524288 B         19    MALLOC_SMALL
  3670016 B           0 B     2342912 B         27    IOAccelerator (graphics)
  3522560 B           0 B           0 B         11    Owned physical footprint (unmapped) (graphics)
    65536 B           0 B           0 B          2    IOAccelerator
        0 B    15728640 B           0 B         32    mapped file
        ---           ---           ---        ---    ---
 75497472 B    15728640 B     2867200 B        361    TOTAL

Auxiliary data:
    phys_footprint: 75513856 B
    phys_footprint_peak: 193986560 B
";

    #[test]
    fn qa1_the_memory_is_read_with_the_graphics_apart() {
        let memory = parse_footprint(REPORT).unwrap();
        assert_eq!(memory.total, 75_513_856);
        assert_eq!(memory.peak, 193_986_560);
        assert_eq!(
            memory.without_graphics,
            75_513_856 - 41_943_040 - 3_670_016 - 3_522_560
        );
    }

    /// Another version of the tool must not become a zero in the trend.
    #[test]
    fn qa1_a_report_that_is_not_understood_is_an_error() {
        for (what, text) in [
            ("phys_footprint:", REPORT.replace("phys_footprint:", "x:")),
            (
                "phys_footprint_peak:",
                REPORT.replace("phys_footprint_peak", "x"),
            ),
            ("phys_footprint:", REPORT.replace("75513856 B", "72 MB")),
            ("no categories", REPORT.replace(" B ", " bytes ")),
            ("phys_footprint:", String::new()),
        ] {
            let error = parse_footprint(&text).unwrap_err();
            assert!(error.contains(what), "{what}: {error}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn qa1_the_memory_of_a_real_process_is_read() {
        let memory = Memory::of(std::process::id()).unwrap();
        assert!(memory.total > 100_000 && memory.peak >= memory.total / 2);
        assert!(memory.without_graphics <= memory.total);
    }
}
