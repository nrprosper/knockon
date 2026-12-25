//! Finds files whose path fits a few typed letters.

/// How well a path fits. Lower is better, and the parts matter in this order.
type Score = (u8, usize, usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub index: usize,
    /// The bytes of the path that fit, to highlight them.
    pub bytes: Vec<usize>,
}

/// The best matches first. Equal ones keep the order they came in.
pub fn find(paths: &[String], text: &str, limit: usize) -> Vec<Match> {
    let text = text.trim().to_ascii_lowercase().replace(' ', "");
    let mut found: Vec<(Score, Match)> = paths
        .iter()
        .enumerate()
        .filter_map(|(index, path)| {
            let (score, bytes) = fit(path, text.as_bytes())?;
            Some((score, Match { index, bytes }))
        })
        .collect();
    found.sort_by_key(|(score, found)| (*score, found.index));
    found.truncate(limit);
    found.into_iter().map(|(_, found)| found).collect()
}

fn fit(path: &str, text: &[u8]) -> Option<(Score, Vec<usize>)> {
    if text.is_empty() {
        return Some(((0, 0, 0), Vec::new()));
    }
    let lower = path.to_ascii_lowercase();
    let name_start = path.rfind('/').map_or(0, |slash| slash + 1);
    let name = &lower.as_bytes()[name_start..];
    let whole = |start: usize| (start..start + text.len()).collect::<Vec<_>>();
    if let Some(at) = position(name, text) {
        let tier = match (at, name.get(text.len())) {
            (0, None | Some(b'.')) => 0,
            (0, _) => 1,
            _ if is_word_start(path.as_bytes(), name_start + at) => 2,
            _ => 3,
        };
        return Some(((tier, 0, path.len()), whole(name_start + at)));
    }
    if let Some(bytes) = spread(path.as_bytes(), lower.as_bytes(), name_start, text) {
        return Some(((4, gaps(&bytes), path.len()), bytes));
    }
    if let Some(at) = position(lower.as_bytes(), text) {
        return Some(((5, 0, path.len()), whole(at)));
    }
    // Almost every long path has a few letters somewhere, so here each run must start a word.
    let bytes = spread(path.as_bytes(), lower.as_bytes(), 0, text)?;
    let is_loose = |(index, at): (usize, &usize)| {
        let goes_on = index > 0 && bytes[index - 1] + 1 == *at;
        !goes_on && !is_word_start(path.as_bytes(), *at)
    };
    if bytes.iter().enumerate().any(is_loose) {
        return None;
    }
    Some(((6, gaps(&bytes), path.len()), bytes))
}

fn position(inside: &[u8], text: &[u8]) -> Option<usize> {
    inside.windows(text.len()).position(|part| part == text)
}

// Letters in order but apart. Going on, or starting a word, is better than any other letter.
fn spread(path: &[u8], lower: &[u8], from: usize, text: &[u8]) -> Option<Vec<usize>> {
    let mut bytes: Vec<usize> = Vec::with_capacity(text.len());
    for (typed, letter) in text.iter().enumerate() {
        let next = bytes.last().map_or(from, |last| last + 1);
        let mut places = (next..lower.len()).filter(|at| lower[*at] == *letter);
        let first = places.next()?;
        let word = std::iter::once(first)
            .chain(places)
            .find(|at| is_word_start(path, *at))
            // Jumping ahead must leave enough letters for the rest.
            .filter(|at| holds(&lower[at + 1..], &text[typed + 1..]));
        let goes_on = first == next && typed > 0;
        bytes.push(if goes_on {
            first
        } else {
            word.unwrap_or(first)
        });
    }
    Some(bytes)
}

fn holds(inside: &[u8], text: &[u8]) -> bool {
    let mut letters = inside.iter();
    text.iter()
        .all(|wanted| letters.any(|letter| letter == wanted))
}

fn is_word_start(path: &[u8], at: usize) -> bool {
    let Some(before) = at.checked_sub(1).map(|before| path[before]) else {
        return true;
    };
    !before.is_ascii_alphanumeric()
        || (path[at].is_ascii_uppercase() && !before.is_ascii_uppercase())
}

fn gaps(bytes: &[usize]) -> usize {
    bytes
        .windows(2)
        .filter(|pair| pair[1] != pair[0] + 1)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(text: &str) -> Vec<&'static str> {
        const PATHS: [&str; 7] = [
            "src/modules/users/services/users.ts",
            "src/modules/users/usersModule.ts",
            "src/modules/orders/orders.controller.ts",
            "src/modules/orders/createOrder.dto.ts",
            "src/common/money.ts",
            "test/users.spec.ts",
            "README.md",
        ];
        let paths: Vec<_> = PATHS.iter().map(|path| (*path).to_owned()).collect();
        let found = find(&paths, text, 10);
        found.iter().map(|found| PATHS[found.index]).collect()
    }

    #[test]
    fn the_file_name_counts_more_than_its_folders() {
        assert_eq!(
            best("users")[..2],
            ["test/users.spec.ts", "src/modules/users/services/users.ts"]
        );
        assert_eq!(best("order")[0], "src/modules/orders/orders.controller.ts");
        assert_eq!(best("money"), ["src/common/money.ts"]);
    }

    #[test]
    fn first_letters_of_words_are_enough() {
        assert_eq!(best("cod")[0], "src/modules/orders/createOrder.dto.ts");
        assert_eq!(best("um")[0], "src/modules/users/usersModule.ts");
        assert_eq!(best("services/us"), ["src/modules/users/services/users.ts"]);
        assert_eq!(best("mom")[0], "src/modules/users/usersModule.ts");
        assert_eq!(best("cmny"), [""; 0]);
        assert_eq!(best("xyz"), [""; 0]);
        assert_eq!(best("").len(), 7);
    }

    #[test]
    fn says_which_letters_fit() {
        let paths = ["src/createOrder.dto.ts".to_owned()];
        assert_eq!(find(&paths, "cod", 1)[0].bytes, [4, 10, 16]);
        assert_eq!(find(&paths, "order", 1)[0].bytes, [10, 11, 12, 13, 14]);
    }
}
