use std::env;
use std::path::Path;

use knockon_ask::Question;
use knockon_protocol::ImpactScope;

/// Checks more when Git commits something else than what is staged.
///
/// During `git commit --all` or `git commit FILE`, a hook gets a temporary index. The daemon only
/// knows the usual one, so it would find nothing and call that good news.
pub fn widen(question: Question) -> Question {
    let index = env::var_os("GIT_INDEX_FILE");
    if question != Question::Impact(ImpactScope::Staged)
        || is_usual(index.as_deref().map(Path::new))
    {
        return question;
    }
    eprintln!("This commit isn't what is staged, so every uncommitted edit is checked.");
    Question::Impact(ImpactScope::Uncommitted)
}

fn is_usual(index: Option<&Path>) -> bool {
    index.is_none_or(|index| index.file_name().is_some_and(|name| name == "index"))
}
