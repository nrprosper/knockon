use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema::{
    PermissionOptionId, PermissionOptionKind, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome, ToolCallContent, ToolCallUpdateFields,
    ToolKind,
};

/// Answers to a finished plan that go on in another mode. The one that never asks isn't here.
const AFTER_PLAN: [&str; 2] = ["exit-plan-auto", "exit-plan-accept-edits"];

/// Something that the agent may only do after a yes. Dropping it is a no.
pub struct Permission {
    pub title: String,
    /// What the agent wants to do after planning, as Markdown.
    pub plan: Option<String>,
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
        // After a plan it only chooses the mode, which the window shows.
        let choices = request.options.iter().filter_map(|option| {
            let is_yes = match option.kind {
                PermissionOptionKind::AllowOnce => true,
                PermissionOptionKind::AllowAlways if AFTER_PLAN.contains(&&*option.option_id.0) => {
                    true
                }
                PermissionOptionKind::RejectOnce => false,
                _ => return None,
            };
            Some(Choice {
                name: option.name.clone(),
                is_yes,
                id: option.option_id.clone(),
            })
        });
        let fields = &request.tool_call.fields;
        let title = fields.title.clone();
        let is_plan = fields.kind == Some(ToolKind::SwitchMode);
        Self {
            plan: if is_plan { plan(fields) } else { None },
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

fn plan(fields: &ToolCallUpdateFields) -> Option<String> {
    let written = fields
        .raw_input
        .as_ref()
        .and_then(|input| input["plan"].as_str());
    written.map(str::to_owned)
}

/// Whether it asks for one of knockon's own answers, which never change a file.
/// A project can have a server with the same name, so where it comes from counts too.
pub fn is_our_tool(request: &RequestPermissionRequest) -> bool {
    let meta = request.tool_call.meta.as_ref();
    let Some(server) = meta.and_then(|meta| meta.get("claudeCode")?.get("mcpServer")) else {
        return false;
    };
    server["name"] == "knockon" && server["source"] == "dynamic"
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

    use agent_client_protocol::v1::schema::{PermissionOption, ToolCallLocation, ToolCallUpdate};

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
    #[test]
    fn only_our_own_server_answers_without_a_question() {
        let asks = |name: &str, source: &str| {
            let mut asks = request(ToolKind::Other, &[]);
            let server = serde_json::json!({ "name": name, "source": source });
            let meta = serde_json::json!({ "claudeCode": { "mcpServer": server } });
            asks.tool_call.meta = meta.as_object().cloned();
            is_our_tool(&asks)
        };
        assert!(asks("knockon", "dynamic"));
        assert!(!asks("knockon", "project"));
        assert!(!asks("other", "dynamic"));
        assert!(!is_our_tool(&request(ToolKind::Other, &[])));
    }

    #[test]
    fn a_yes_to_a_plan_never_leads_to_a_mode_that_does_not_ask() {
        let mut asks = request(ToolKind::SwitchMode, &[]);
        asks.tool_call.fields.raw_input = Some(serde_json::json!({ "plan": "1. Rename" }));
        let always =
            |id: &'static str| PermissionOption::new(id, id, PermissionOptionKind::AllowAlways);
        let ids = ["exit-plan-auto", "exit-plan-bypass", "allow-with-updates"];
        asks.options.extend(ids.map(always));
        let permission = Permission::new(&asks, |_| {});
        let names: Vec<_> = permission
            .choices
            .iter()
            .map(|choice| &*choice.name)
            .collect();
        assert_eq!(names, ["Allow", "exit-plan-auto"]);
        assert_eq!(permission.plan.as_deref(), Some("1. Rename"));
    }
}
