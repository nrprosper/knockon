use knockon_engine::EngineError;
use knockon_impact::ImpactError;
use knockon_protocol::ImpactScope;

use crate::support::Project;

const NOTHING: [&str; 0] = [];

fn shop(name: &str) -> Project {
    let files = [
        (
            "src/price.ts",
            "export function price(amount: number) {\n  return amount * 2;\n}\n\nexport const tax = 3;\n",
        ),
        ("src/index.ts", "export * from './price';\n"),
        (
            "src/cart.ts",
            "import { price, tax } from '.';\n\nexport class Cart {\n  total(): number {\n    return price(1) + tax;\n  }\n}\n",
        ),
        ("src/old.ts", "export const wrong: string = 1;\n"),
    ];
    Project::with(name, &files)
}

#[test]
fn only_new_errors_count() {
    let project = shop("new-errors");
    // The old error moves down and stays the same error.
    project.write(
        "src/old.ts",
        "export const fine = 1;\n\nexport const wrong: string = 1;\n",
    );
    let found = project.impact();
    assert_eq!(found.touches, ["added fine"]);
    assert_eq!(found.breaks, NOTHING);

    project.write(
        "src/old.ts",
        "export const wrong: string = 1;\nexport const worse: string = 2;\n",
    );
    let found = project.impact();
    assert_eq!(found.causes, ["src/old.ts:2 worse"]);
}

#[test]
fn comments_blank_lines_and_formatting_change_nothing() {
    let project = shop("formatting");
    project.write(
        "src/price.ts",
        "// A note\nexport function price(\n  amount: number\n) {\n\n  return amount * 2;\n}\n\nexport const tax = 3;\n",
    );
    let found = project.impact();
    assert_eq!(found.touches, NOTHING);
    assert_eq!(found.used_at, NOTHING);
}

#[test]
fn a_removed_symbol_breaks_code_behind_a_barrel() {
    let project = shop("removed");
    project.write("src/price.ts", "export const tax = 3;\n");
    let found = project.impact();
    assert_eq!(found.touches, ["removed price"]);
    assert_eq!(found.causes, ["src/cart.ts:1 price"]);
}

#[test]
fn a_deleted_file_breaks_those_that_import_it() {
    let project = shop("deleted");
    project.delete("src/price.ts");
    let found = project.impact();
    assert_eq!(found.touches, ["removed price", "removed tax"]);
    assert!(
        found.breaks.contains(&"src/index.ts:1".to_owned()),
        "{found:?}"
    );
}

#[test]
fn a_moved_file_breaks_its_importers_but_changes_no_symbol() {
    let project = shop("moved");
    let text = std::fs::read_to_string(project.root.join("src/price.ts")).unwrap();
    project.delete("src/price.ts");
    project.write("src/money/price.ts", &text);
    project.git(&["add", "--all"]);
    let found = project.impact();
    assert_eq!(found.touches, NOTHING);
    assert_eq!(found.breaks, ["src/index.ts:1"]);
}

#[test]
fn an_edited_barrel_breaks_those_behind_it() {
    let project = shop("barrel");
    project.write("src/index.ts", "export { price } from './price';\n");
    let found = project.impact();
    assert_eq!(found.touches, NOTHING);
    assert_eq!(found.breaks, ["src/cart.ts:1"]);
}

#[test]
fn a_member_of_a_type_reaches_code_that_never_names_it() {
    let files = [
        (
            "src/user.ts",
            "export interface User {\n  id: number;\n}\nexport type Point = {\n  x: number;\n  y: number;\n};\n",
        ),
        (
            "src/make.ts",
            "import { Point, User } from './user';\nexport const user: User = { id: 1 };\nexport const at = (point: Point) => point.y;\n",
        ),
    ];
    let project = Project::with("members", &files);
    project.replace(
        "src/user.ts",
        "  id: number;\n",
        "  id: number;\n  name: string;\n",
    );
    let found = project.impact();
    assert_eq!(found.touches, ["added User.name"]);
    assert_eq!(found.causes, ["src/make.ts:2 User.name"]);

    project.replace("src/user.ts", "  name: string;\n", "");
    project.replace("src/user.ts", "  y: number;\n", "");
    let found = project.impact();
    assert_eq!(found.touches, ["changed Point"]);
    assert_eq!(found.causes, ["src/make.ts:3 Point"]);
}

#[test]
fn staged_code_is_checked_without_the_other_edits() {
    let project = shop("staged");
    project.replace("src/price.ts", "amount: number", "amount: string");
    project.git(&["add", "--all"]);
    // On disk everything is fine again, and one line lower.
    project.replace("src/price.ts", "amount: string", "amount: number");
    project.replace("src/cart.ts", "\n\nexport", "\n\n// A note\nexport");
    let staged = project.impact_of(ImpactScope::Staged);
    assert_eq!(staged.touches, ["changed price"]);
    assert_eq!(staged.breaks, ["src/cart.ts:5", "src/price.ts:2"]);
    let all = project.impact();
    assert_eq!(all.touches, NOTHING);
    assert_eq!(all.breaks, NOTHING);
}

#[test]
fn a_branch_is_compared_with_where_it_started() {
    let project = shop("branch");
    project.git(&["switch", "--quiet", "--create", "topic"]);
    project.replace("src/price.ts", "amount: number", "amount: string");
    project.commit();
    assert_eq!(project.impact().touches, NOTHING);
    let found = project.impact_of(ImpactScope::Branch);
    assert_eq!(found.base, "main");
    assert_eq!(found.touches, ["changed price"]);
    assert_eq!(found.breaks, ["src/cart.ts:5", "src/price.ts:2"]);
}

#[test]
fn an_edited_test_is_affected_by_itself() {
    let project = Project::sample("edited-test");
    project.replace("test/users.spec.ts", "'admin');", "'viewer');");
    let found = project.impact();
    assert_eq!(found.touches, NOTHING);
    assert_eq!(found.tests, ["UsersService › finds a created user"]);
}

#[test]
fn a_constructor_reaches_those_who_make_the_class() {
    let project = Project::sample("constructor");
    project.replace(
        "src/modules/orders/services/orders.ts",
        "private readonly limit: number,",
        "private readonly limit: number,\n    private readonly extra: string,",
    );
    let found = project.impact();
    assert_eq!(found.touches, ["changed OrdersService.constructor"]);
    assert_eq!(found.breaks, ["test/orders.spec.ts:15"]);
    assert_eq!(
        found.tests,
        ["OrdersService › charges the email of the user"]
    );
}

#[test]
fn a_renamed_parameter_property_breaks_those_who_read_it() {
    let files = [
        (
            "a.ts",
            "export class A {\n  constructor(\n    public readonly size: number,\n  ) {}\n}\n",
        ),
        (
            "b.ts",
            "import type { A } from './a';\nexport const f = (a: A) => a.size;\n",
        ),
    ];
    let project = Project::with("parameter", &files);
    project.replace("a.ts", "size", "length");
    let found = project.impact();
    assert_eq!(found.touches, ["changed A.constructor"]);
    assert_eq!(found.causes, ["b.ts:2 A.constructor"]);
}

#[test]
fn an_error_belongs_to_the_change_it_points_at() {
    let project = Project::sample("two-on-one-line");
    project.replace(
        "src/modules/users/services/users.ts",
        "findOne(id: number): User {",
        "findOne(id: number): User | undefined {",
    );
    project.replace("src/modules/users/entities/user.ts", "email:", "address:");
    let found = project.impact();
    let at_orders = |cause: &&String| cause.starts_with("src/modules/orders/services/orders.ts:19");
    let causes: Vec<_> = found.causes.iter().filter(at_orders).collect();
    let place = "src/modules/orders/services/orders.ts:19";
    let wanted = ["User.email", "UsersService.findOne"].map(|cause| format!("{place} {cause}"));
    assert_eq!(causes, wanted.iter().collect::<Vec<_>>());
    let missing = "src/modules/users/services/users.ts:11 User.address";
    assert!(
        found.causes.contains(&missing.to_owned()),
        "{:?}",
        found.causes
    );
}

#[test]
fn packages_that_must_be_built_first_are_named() {
    let files = [
        ("package.json", r#"{ "name": "all" }"#),
        (
            "users/package.json",
            r#"{ "name": "@shop/users", "types": "dist/index.d.ts" }"#,
        ),
        ("users/tsconfig.json", "{}"),
        (
            "users/index.ts",
            "export const find = (id: number) => id;\n",
        ),
        ("orders/tsconfig.json", "{}"),
        (
            "orders/index.ts",
            "import { find } from '@shop/users';\nfind(1);\n",
        ),
    ];
    let project = Project::with("packages", &files);
    project.replace("users/index.ts", "=> id", "=> id + 1");
    assert_eq!(project.impact().unseen, NOTHING, "its type is the same");
    project.replace("users/index.ts", "id: number", "id: string");
    assert_eq!(project.impact().unseen, ["@shop/users"]);

    // With a path to the source, the other package sees every edit.
    let paths = r#"{ "compilerOptions": { "paths": { "@shop/users": ["../users/index.ts"] } } }"#;
    let files = files.map(|(name, text)| match name {
        "orders/tsconfig.json" => (name, paths),
        _ => (name, text),
    });
    let project = Project::with("linked-packages", &files);
    project.replace("users/index.ts", "id: number", "id: string");
    let found = project.impact();
    assert_eq!(found.unseen, NOTHING);
    assert_eq!(found.breaks, ["orders/index.ts:2"]);
}

#[test]
fn an_edit_inside_a_body_checks_no_other_file() {
    let project = shop("inside-a-body");
    project.replace("src/price.ts", "amount * 2", "amount * 4");
    let inside = project.impact();
    assert_eq!(inside.steps, 2, "one symbol and its own file: {inside:?}");
    assert_ne!(inside.used_at, NOTHING);
    project.replace("src/price.ts", "amount: number", "amount: string");
    assert!(project.impact().steps > 2);
}

#[test]
fn a_cancelled_analysis_stops_without_a_last_page() {
    let project = shop("cancelled");
    project.replace("src/price.ts", "amount: number", "amount: string");
    let (result, pages) = project.cancelled_impact();
    let is_cancelled = matches!(result, Err(ImpactError::Engine(EngineError::Cancelled)));
    assert!(is_cancelled, "{result:?}");
    assert!(pages.iter().all(|page| !page.last));
    assert_ne!(project.impact().breaks, NOTHING, "the next one still works");
}

#[test]
fn another_type_with_the_same_name_is_a_change() {
    let files = [
        ("a.ts", "export interface User {\n  id: number;\n}\n"),
        ("b.ts", "export interface User {\n  name: string;\n}\n"),
        (
            "load.ts",
            "import { User } from './a';\n\nexport function load(): User {\n  return null!;\n}\n",
        ),
        (
            "use.ts",
            "import { load } from './load';\n\nexport const id = load().id;\n",
        ),
    ];
    let project = Project::with("same-name", &files);
    project.replace(
        "load.ts",
        "import { User } from './a';\n\nexport function load(): User {",
        "import { User } from './b';\n\nexport function load(): User {\n  // From b now",
    );
    assert_eq!(project.impact().breaks, ["use.ts:3"]);

    // Without an edited import, only the types themselves can tell.
    let files = [
        ("a.ts", "export interface User {\n  id: number;\n}\n"),
        ("b.ts", "export interface User {\n  name: string;\n}\n"),
        (
            "load.ts",
            "import * as a from './a';\nimport * as b from './b';\n\nexport const load = (): a.User => null!;\nexport type B = b.User;\n",
        ),
        (
            "use.ts",
            "import { load } from './load';\n\nexport const id = load().id;\n",
        ),
    ];
    let project = Project::with("same-name-in-modules", &files);
    project.replace("load.ts", "(): a.User", "(): b.User");
    assert_eq!(project.impact().breaks, ["use.ts:3"]);
}

#[test]
fn an_old_error_on_an_edited_line_is_not_new() {
    let text = "nowhere();\nnowhere();\nnowhere();\nnowhere(1);\n";
    let project = Project::with("same-errors", &[("a.ts", text)]);
    project.replace("a.ts", "nowhere(1);", "nowhere(2);");
    assert_eq!(project.impact().breaks, [""; 0]);
    project.replace("a.ts", "nowhere(2);", "nowhere(2);\nnowhere(3);");
    assert_eq!(project.impact().breaks.len(), 1);
}
