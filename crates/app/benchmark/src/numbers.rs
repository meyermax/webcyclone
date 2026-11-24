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

#[cfg(test)]
mod tests {
    use super::*;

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
