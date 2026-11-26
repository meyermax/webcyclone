//! Statistics of a few numbers.

/// The middle of the numbers and how far they go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub median: f64,
    pub min: f64,
    pub max: f64,
}

impl Summary {
    /// `None` without numbers.
    pub fn of(numbers: impl IntoIterator<Item = f64>) -> Option<Self> {
        let mut numbers: Vec<f64> = numbers.into_iter().collect();
        numbers.sort_by(f64::total_cmp);
        let (min, max) = (*numbers.first()?, *numbers.last()?);
        let middle = numbers.len() / 2;
        let median = if numbers.len().is_multiple_of(2) {
            f64::midpoint(numbers[middle - 1], numbers[middle])
        } else {
            numbers[middle]
        };
        Some(Self { median, min, max })
    }
}

/// How long most of many things took, and the longest of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Percentiles {
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

impl Percentiles {
    /// Every percentile is one of the numbers. `None` without numbers.
    pub fn of(numbers: impl IntoIterator<Item = f64>) -> Option<Self> {
        let mut numbers: Vec<f64> = numbers.into_iter().collect();
        numbers.sort_by(f64::total_cmp);
        let max = *numbers.last()?;
        let percentile = |percent: usize| numbers[(numbers.len() * percent).div_ceil(100) - 1];
        Some(Self {
            p50: percentile(50),
            p95: percentile(95),
            p99: percentile(99),
            max,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa1_percentiles_are_numbers_that_many_are_not_above() {
        assert_eq!(Percentiles::of([]), None);
        let one = Percentiles::of([7.]).unwrap();
        assert_eq!([one.p50, one.p95, one.p99, one.max], [7.; 4]);
        // From 2000 to 1.
        let many = Percentiles::of((1..=2000).rev().map(f64::from)).unwrap();
        assert_eq!(
            [many.p50, many.p95, many.p99, many.max],
            [1000., 1900., 1980., 2000.]
        );
    }

    #[test]
    fn qa1_the_median_does_not_depend_on_the_order() {
        let summary = |numbers: &[f64]| Summary::of(numbers.iter().copied());
        let expected = |median, min, max| Some(Summary { median, min, max });
        assert_eq!(summary(&[]), None);
        assert_eq!(summary(&[5.]), expected(5., 5., 5.));
        assert_eq!(summary(&[30., 10., 20.]), expected(20., 10., 30.));
        assert_eq!(summary(&[9., 1., 4., 2.]), expected(3., 1., 9.));
    }
}
