//! Stack search. Compute alternate matches once per query, outside the paint loop.
use notedd_core::store::Note;
use std::collections::HashMap;

#[cfg(test)]
fn fallback(notes: &[Note], query: &str) -> HashMap<String, String> {
    filtered(notes.iter(), query)
}

pub fn filtered<'a>(notes: impl Iterator<Item = &'a Note> + Clone, query: &str) -> HashMap<String, String> {
    let mut results = HashMap::new();
    if query.is_empty() || notes.clone().any(|n| n.lower.contains(query)) {
        return results;
    }
    if let Some(other) = other_layout(query) {
        for n in notes.clone() {
            if n.lower.contains(&other) {
                results.insert(n.id.clone(), other.clone());
            }
        }
    }
    if !results.is_empty()
        || !(4..=48).contains(&query.chars().count())
        || !query.chars().all(char::is_alphabetic)
    {
        return results;
    }
    for n in notes {
        if let Some(word) = n
            .lower
            .split(|c: char| !c.is_alphabetic())
            .find(|w| similar(query, w))
        {
            results.insert(n.id.clone(), word.to_owned());
        }
    }
    results
}

fn other_layout(query: &str) -> Option<String> {
    let en = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
    let ru = "йцукенгшщзхъфывапролджэячсмитьбюё";
    let (from, to) = if query.chars().any(|c| c.is_ascii_alphabetic()) {
        (en, ru)
    } else {
        (ru, en)
    };
    let mut letters = 0;
    let mut result = String::new();
    for c in query.chars() {
        if let Some((_, mapped)) = from.chars().zip(to.chars()).find(|&(key, _)| key == c) {
            letters += 1;
            result.push(mapped);
        } else if c.is_alphabetic() {
            return None;
        } else {
            result.push(c);
        }
    }
    (letters >= 2).then_some(result)
}

// One insertion, deletion, substitution or adjacent transposition, in Unicode characters.
fn similar(query: &str, word: &str) -> bool {
    let mut a = query.chars();
    let mut b = word.chars();
    loop {
        let (before_a, before_b) = (a.as_str(), b.as_str());
        let (x, y) = (a.next(), b.next());
        if x != y {
            let (left, right) = (a.as_str(), b.as_str());
            return left == right
                || left == before_b
                || right == before_a
                || (a.next() == y && b.next() == x && a.as_str() == b.as_str());
        }
        if x.is_none() {
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Note {
        Note::new(text.into(), 0, text.into(), 0)
    }

    #[test]
    fn layout_works_both_ways_and_exact_text_wins() {
        assert_eq!(fallback(&[note("Привет!")], "ghbdtn")["Привет!"], "привет");
        assert_eq!(fallback(&[note("Hello")], "руддщ")["Hello"], "hello");
        assert!(fallback(&[note("ghbdtn"), note("Привет!")], "ghbdtn").is_empty());
    }

    #[test]
    fn only_one_typo_for_longer_words() {
        for q in ["зметка", "замекта", "заметтка", "заметкя", "заметкаа"]
        {
            assert_eq!(
                fallback(&[note("Новая заметка!")], q)["Новая заметка!"],
                "заметка"
            );
        }
        assert!(fallback(&[note("дом")], "дым").is_empty());
        assert!(fallback(&[note("заметка")], "замочк").is_empty());
        assert!(!similar("test", "te"));
        assert!(fallback(&[note("заметка")], "заметк").is_empty());
    }
}
