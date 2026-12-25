use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema::{
    PermissionOptionId, PermissionOptionKind, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome, ToolCallContent, ToolKind,
};

/// Something that the agent may only do after a yes. Dropping it is a no.
pub struct Permission {
    pub title: String,
    pub choices: Vec<Choice>,
    answer: Box<dyn FnOnce(RequestPermissionResponse) + Send>,
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub name: String,
    pub is_yes: bool,
    id: PermissionOptionId,
}

impl Permission {
    pub fn new(
        request: &RequestPermissionRequest,
        answer: impl FnOnce(RequestPermissionResponse) + Send + 'static,
    ) -> Self {
        // A yes for everything that follows would outlive the question on the screen.
        let choices = request.options.iter().filter_map(|option| {
            let is_yes = match option.kind {
                PermissionOptionKind::AllowOnce => true,
                PermissionOptionKind::RejectOnce => false,
                _ => return None,
            };
            Some(Choice {
                name: option.name.clone(),
                is_yes,
                id: option.option_id.clone(),
            })
        });
        let title = request.tool_call.fields.title.clone();
        Self {
            title: title.unwrap_or_else(|| "Do something that it didn't name".to_owned()),
            choices: choices.collect(),
            answer: Box::new(answer),
        }
    }

    pub fn choose(self, choice: &Choice) {
        let chosen = SelectedPermissionOutcome::new(choice.id.clone());
        let outcome = RequestPermissionOutcome::Selected(chosen);
        (self.answer)(RequestPermissionResponse::new(outcome));
    }

    pub fn cancel(self) {
        let outcome = RequestPermissionOutcome::Cancelled;
        (self.answer)(RequestPermissionResponse::new(outcome));
    }

    pub fn allow(self) -> Result<(), Self> {
        match self.choices.iter().find(|choice| choice.is_yes).cloned() {
            Some(choice) => {
                self.choose(&choice);
                Ok(())
            }
            None => Err(self),
        }
    }
}

/// Whether it only edits files of the copy, which the user looks at before taking them over.
pub fn is_harmless(request: &RequestPermissionRequest, copy: &Path) -> bool {
    let fields = &request.tool_call.fields;
    if fields.kind != Some(ToolKind::Edit) {
        return false;
    }
    let mut files: Vec<&Path> = Vec::new();
    for location in fields.locations.iter().flatten() {
        files.push(&location.path);
    }
    for content in fields.content.iter().flatten() {
        if let ToolCallContent::Diff(diff) = content {
            files.push(&diff.path);
        }
    }
    !files.is_empty() && files.iter().all(|file| is_inside(file, copy))
}

/// Links count for where they lead, so the shared packages are outside.
fn is_inside(file: &Path, copy: &Path) -> bool {
    let is_plain = |part| matches!(part, Component::Normal(_) | Component::RootDir);
    if !file.is_absolute() || !file.components().all(is_plain) {
        return false;
    }
    let Some(real) = real_path(file) else {
        return false;
    };
    real.strip_prefix(copy)
        .is_ok_and(|inside| inside.iter().next().is_some_and(|first| first != ".git"))
}

fn real_path(file: &Path) -> Option<PathBuf> {
    if file.symlink_metadata().is_ok() {
        return file.canonicalize().ok();
    }
    Some(real_path(file.parent()?)?.join(file.file_name()?))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::{env, fs, process};

    use agent_client_protocol::v1::schema::{
        PermissionOption, ToolCallLocation, ToolCallUpdate, ToolCallUpdateFields,
    };

    use super::*;

    fn request(kind: ToolKind, files: &[&Path]) -> RequestPermissionRequest {
        let locations = files.iter().map(|file| ToolCallLocation::new(*file));
        let fields = ToolCallUpdateFields::new()
            .kind(kind)
            .locations(locations.collect::<Vec<_>>());
        let yes = PermissionOption::new("yes", "Allow", PermissionOptionKind::AllowOnce);
        RequestPermissionRequest::new("s", ToolCallUpdate::new("t", fields), vec![yes])
    }

    #[test]
    fn only_edits_of_the_copy_need_no_question() {
        let folder = env::temp_dir().join(format!("knockon-permission-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("copy/src")).unwrap();
        fs::create_dir_all(folder.join("project/node_modules")).unwrap();
        let folder = folder.canonicalize().unwrap();
        let copy = folder.join("copy");
        fs::write(copy.join("src/a.ts"), "").unwrap();
        symlink(
            folder.join("project/node_modules"),
            copy.join("node_modules"),
        )
        .unwrap();
        symlink(folder.join("project/gone.ts"), copy.join("broken.ts")).unwrap();

        let harmless = |kind, files: &[&Path]| is_harmless(&request(kind, files), &copy);
        let file = copy.join("src/a.ts");
        assert!(harmless(ToolKind::Edit, &[&file]));
        assert!(harmless(ToolKind::Edit, &[&copy.join("src/new/b.ts")]));

        assert!(!harmless(ToolKind::Execute, &[&file]));
        assert!(!harmless(ToolKind::Edit, &[]));
        assert!(!harmless(ToolKind::Edit, &[Path::new("src/a.ts")]));
        for outside in [
            folder.join("project/a.ts"),
            copy.join("../project/a.ts"),
            copy.join("node_modules/pkg/index.js"),
            copy.join("broken.ts"),
            copy.join(".git"),
            copy.clone(),
        ] {
            assert!(!harmless(ToolKind::Edit, &[&outside]), "{outside:?}");
            assert!(!harmless(ToolKind::Edit, &[&file, &outside]), "{outside:?}");
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
