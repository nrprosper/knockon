use crate::support::{Sample, notes, refusal, text_of};

const USER: &str = "\
export class User {
  constructor(public email: string) {}
}
";

#[test]
fn a_name_changes_through_every_file_that_passes_it_on() {
    let files = [
        ("lib/user.ts", USER),
        (
            "lib/index.ts",
            "export { User } from './user';\nexport { User as Person } from './user';\n",
        ),
        ("lib/all.ts", "export * from './index';\n"),
        (
            "main.ts",
            "import * as all from './lib/all';\nimport { User, Person } from './lib';\n\
             const box = { User };\nvoid [new User('a'), new all.User('b'), Person, box.User];\n\
             export { User };\n",
        ),
        (
            "last.ts",
            "import { User as Again } from './main';\nvoid Again;\n",
        ),
    ];
    let sample = Sample::with("rename-barrels", &files);
    for (file, mark) in [("lib/user.ts", "class |User"), ("main.ts", "new |User(")] {
        let plan = sample.rename(file, mark, "Client").unwrap();
        assert_eq!(
            text_of(&plan, "lib/index.ts"),
            "export { Client } from './user';\nexport { Client as Person } from './user';\n"
        );
        // The key of the object is another name, and it stays.
        assert_eq!(
            text_of(&plan, "main.ts"),
            "import * as all from './lib/all';\nimport { Client, Person } from './lib';\n\
             const box = { User: Client };\n\
             void [new Client('a'), new all.Client('b'), Person, box.User];\n\
             export { Client };\n"
        );
        assert_eq!(
            text_of(&plan, "last.ts"),
            "import { Client as Again } from './main';\nvoid Again;\n"
        );
        assert_eq!((sample.errors(&plan), notes(&plan)), (vec![], vec![]));
    }
}

#[test]
fn an_alias_only_changes_in_its_own_file() {
    let main = "import { User as Person } from './user';\nvoid Person;\n";
    let sample = Sample::with("rename-alias", &[("user.ts", USER), ("main.ts", main)]);
    let plan = sample.rename("main.ts", "void |Person", "Human").unwrap();
    assert_eq!(plan.files.len(), 1);
    assert_eq!(
        text_of(&plan, "main.ts"),
        "import { User as Human } from './user';\nvoid Human;\n"
    );
}

#[test]
fn a_property_keeps_the_variables_that_hold_it() {
    let main = "\
import { User } from './user';
export const show = ({ email }: User) => email;
export const make = (email: string) => ({ email }) satisfies User;
";
    let sample = Sample::with("rename-property", &[("user.ts", USER), ("main.ts", main)]);
    let plan = sample.rename("user.ts", "public |email", "mail").unwrap();
    let expected = "\
import { User } from './user';
export const show = ({ mail: email }: User) => email;
export const make = (email: string) => ({ mail: email }) satisfies User;
";
    assert_eq!(text_of(&plan, "main.ts"), expected);
    assert_eq!((sample.errors(&plan), notes(&plan)), (vec![], vec![]));

    let plan = sample.rename("main.ts", "make = (|email", "mail").unwrap();
    let last = "export const make = (mail: string) => ({ email: mail }) satisfies User;\n";
    assert!(text_of(&plan, "main.ts").ends_with(last));
    assert_eq!((sample.errors(&plan), notes(&plan)), (vec![], vec![]));
}

// TypeScript accepts all of this, and the code would quietly do something else.
#[test]
fn a_name_that_would_mean_something_else_is_noted() {
    let main = "\
const limit = 1;
const other = 2;
export function sum() {
  const max = 3;
  return limit + max;
}
void other;
";
    let sample = Sample::with("rename-shadowed", &[("main.ts", main)]);
    let plan = sample.rename("main.ts", "const |limit", "max").unwrap();
    assert_eq!(sample.errors(&plan), [""; 0]);
    assert_eq!(
        notes(&plan),
        ["main.ts:5 max already means something else here"]
    );

    let plan = sample.rename("main.ts", "const |max", "limit").unwrap();
    assert_eq!(
        notes(&plan),
        ["main.ts:5 limit would become the renamed max"]
    );
    let plan = sample.rename("main.ts", "const |other", "third").unwrap();
    assert_eq!(notes(&plan), [""; 0]);
}

#[test]
fn a_type_that_no_longer_fits_is_found_where_the_name_isnt_used() {
    let files = [
        ("user.ts", USER),
        (
            "mail.ts",
            "export const send = (to: { email: string }) => to.email;\n",
        ),
        (
            "main.ts",
            "import { send } from './mail';\nimport { User } from './user';\nsend(new User('a'));\n",
        ),
    ];
    let sample = Sample::with("rename-structure", &files);
    let plan = sample.rename("user.ts", "public |email", "mail").unwrap();
    assert_eq!(plan.files.len(), 1);
    let errors = sample.errors(&plan);
    assert!(
        errors.len() == 1 && errors[0].starts_with("main.ts:3 "),
        "{errors:?}"
    );
}

#[test]
fn some_names_are_refused() {
    let main = "import { join } from 'lib';\njoin();\nexport const a = 1;\nexport class B { #c = a; d = this.#c; }\n";
    let files = [
        ("main.ts", main),
        (
            "node_modules/lib/index.d.ts",
            "export declare function join(): void;\n",
        ),
        (
            "node_modules/lib/package.json",
            r#"{ "name": "lib", "types": "index.d.ts" }"#,
        ),
    ];
    let sample = Sample::with("rename-refused", &files);
    let refused = |mark: &str, new: &str| refusal(sample.rename("main.ts", mark, new));
    assert!(refused("const |a", "class").contains("word of the language"));
    assert!(refused("const |a", "yield").contains("word of the language"));
    assert!(refused("const |a", "b c").contains("can't be a name"));
    assert!(refused("const |a", "a").contains("already has this name"));
    assert!(refused("|#c = a", "c").contains("start with #"));
    let reason = refused("|join()", "merge");
    assert!(
        reason.contains("isn't part of the project's own code"),
        "{reason}"
    );
    let plan = sample.rename("main.ts", "|#c = a", "#e").unwrap();
    assert!(text_of(&plan, "main.ts").contains("{ #e = a; d = this.#e; }"));
}

#[test]
fn only_members_can_be_called_like_a_word_of_the_language() {
    let main = "export class Users { remove() {} }\nnew Users().remove();\n";
    let sample = Sample::with("rename-delete", &[("main.ts", main)]);
    let plan = sample.rename("main.ts", "|remove()", "delete").unwrap();
    assert!(text_of(&plan, "main.ts").contains("new Users().delete();"));
    assert_eq!(sample.errors(&plan), [""; 0]);
}

#[test]
fn a_check_that_leaves_files_out_says_so() {
    let user = "import { User } from './user';\nexport declare const user: User;\n";
    let names: Vec<_> = (0..300).map(|number| format!("use{number}.ts")).collect();
    let mut files = vec![("user.ts", "export class User {\n  mail = '';\n}\n")];
    files.extend(names.iter().map(|name| (name.as_str(), user)));
    let sample = Sample::with("rename-limit", &files);
    let plan = sample.rename("user.ts", "|mail", "email").unwrap();
    let text = "user.ts:2 only 300 of the 301 files that use this type are checked";
    assert_eq!(notes(&plan), [text]);
}
