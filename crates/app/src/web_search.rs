//! The web searches offered for selected words: only their addresses. Opening one is left to the
//! system browser, so the app itself never goes on the network.

use keymap::ActionId;

use crate::selection::search_query;

/// A site that selected words can be looked up on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Site {
    Arxiv,
    Scholar,
    Wikipedia,
    /// The whole web. Windows has no way to ask a browser for its own search engine.
    Web,
}

impl Site {
    pub const ALL: [Site; 4] = [Site::Arxiv, Site::Scholar, Site::Wikipedia, Site::Web];

    pub fn action(self) -> ActionId {
        match self {
            Site::Arxiv => ActionId::SearchArxiv,
            Site::Scholar => ActionId::SearchScholar,
            Site::Wikipedia => ActionId::SearchWikipedia,
            Site::Web => ActionId::SearchWeb,
        }
    }

    /// The address that searches this site for `text`, or `None` if it holds no words.
    pub fn url(self, text: &str) -> Option<String> {
        let query = search_query(&join_hyphenated(text));
        if query.is_empty() {
            return None;
        }
        let search = match self {
            Site::Arxiv => "https://arxiv.org/search/?searchtype=all&query=",
            Site::Scholar => "https://scholar.google.com/scholar?q=",
            Site::Wikipedia => "https://en.wikipedia.org/w/index.php?search=",
            Site::Web => "https://www.google.com/search?q=",
        };
        Some(format!("{search}{}", percent_encoded(&query)))
    }
}

/// `text` with the words that a hyphen splits across two lines put back together. A hyphen before
/// a capital or a digit is the word's own ("Navier-Stokes"), and stays.
fn join_hyphenated(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim) {
        let word = out.strip_suffix(['-', '\u{2010}', '\u{ad}']);
        match word.filter(|word| word.ends_with(char::is_alphanumeric)) {
            Some(word) if line.starts_with(char::is_lowercase) => out.truncate(word.len()),
            Some(_) if line.starts_with(char::is_alphanumeric) => {}
            _ => out.push(' '),
        }
        out.push_str(line);
    }
    // The hyphens still in it that only mark where a word may break.
    out.replace('\u{ad}', "")
}

/// `text` in UTF-8 with every byte that could mean something in an address written as `%XX`.
fn percent_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `text` becomes after `q=`.
    fn query(text: &str) -> String {
        let url = Site::Scholar.url(text).expect("an address");
        let query = url.strip_prefix("https://scholar.google.com/scholar?q=");
        query.expect("Scholar's address").to_owned()
    }

    #[test]
    fn each_site_has_its_own_address() {
        let url = |site: Site| site.url("dark matter").expect("an address");
        assert_eq!(
            Site::ALL.map(url),
            [
                "https://arxiv.org/search/?searchtype=all&query=dark%20matter",
                "https://scholar.google.com/scholar?q=dark%20matter",
                "https://en.wikipedia.org/w/index.php?search=dark%20matter",
                "https://www.google.com/search?q=dark%20matter",
            ]
        );
    }

    #[test]
    fn characters_with_a_meaning_in_an_address_are_escaped() {
        assert_eq!(query("Q&A #1"), "Q%26A%20%231");
        assert_eq!(query("50% a+b=c"), "50%25%20a%2Bb%3Dc");
        assert_eq!(query(r#""it's" \ <x>"#), "%22it%27s%22%20%5C%20%3Cx%3E");
        assert_eq!(query("a/b?c;d"), "a%2Fb%3Fc%3Bd");
        assert_eq!(query("x-y_z.~"), "x-y_z.~");
    }

    #[test]
    fn accents_and_other_scripts_are_escaped_as_utf8() {
        assert_eq!(query("Poincaré"), "Poincar%C3%A9");
        assert_eq!(query("نور"), "%D9%86%D9%88%D8%B1");
        assert_eq!(query("光 𝛼"), "%E5%85%89%20%F0%9D%9B%BC");
    }

    #[test]
    fn lines_are_joined_and_so_are_the_words_split_between_them() {
        assert_eq!(query(" two\r\nlines  here\n"), "two%20lines%20here");
        assert_eq!(query("gravi-\r\ntational"), "gravitational");
        assert_eq!(
            query("gravi\u{ad}\ntational wa\u{ad}ves"),
            "gravitational%20waves"
        );
        assert_eq!(query("Navier-\nStokes"), "Navier-Stokes");
        assert_eq!(query("COVID-\n19"), "COVID-19");
        // A dash between words, not in one.
        assert_eq!(query("light -\nor not"), "light%20-%20or%20not");
    }

    #[test]
    fn a_long_selection_is_cut_between_characters() {
        assert_eq!(query(&"é".repeat(5000)), "%C3%A9".repeat(200));
    }

    #[test]
    fn no_words_give_no_address() {
        for text in ["", " \r\n\t ", "\u{ad}"] {
            assert_eq!(Site::Arxiv.url(text), None, "{text:?}");
        }
    }
}
