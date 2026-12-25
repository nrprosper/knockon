use crate::support::{Sample, add, keep, notes, refusal, text_of};

const SERVICE: &str = "\
export interface Finder {
  find(id: number, name?: string): string;
}

export class Users implements Finder {
  constructor(
    // Where it looks.
    private readonly source: string,
    protected limit = 10,
  ) {}

  find(id: number, name?: string): string {
    const found = `${id}`;
    return name ?? found + this.source + this.limit;
  }
}

export class Admins extends Users {
  constructor() {
    super('admins', 5);
  }
}

export const add = (one: number, two: number) => one - two;
export const twice: (value: number, times?: number) => number = value => value * 2;
export function all(first: string, ...rest: string[]) {
  return [first, ...rest];
}
";

const MAIN: &str = "\
import { Finder, Users, add, all, twice } from './service';
const users = new Users('disk');
const finder: Finder = users;
finder.find(1);
finder.find(users.find(2, 'b').length, 'c');
users?.find(3, 'd');
users['find'](4);
const later = users.find;
const list: [string, string] = ['a', 'b'];
void [later, add(1, add(2, 3)), twice(1), all('a', 'b', 'c'), all(...list)];
export { add } from './service';
";

fn sample(name: &str) -> Sample {
    Sample::with(name, &[("service.ts", SERVICE), ("main.ts", MAIN)])
}

#[test]
fn calls_follow_parameters_that_change_places() {
    let sample = sample("signature-order");
    let new = [keep(1, "name: string | undefined"), keep(0, "id: number")];
    let plan = sample.change("main.ts", "finder.|find(1)", &new).unwrap();
    let text = text_of(&plan, "main.ts");
    // The inner call changes inside the outer one, and a value that was left out is filled in.
    for call in [
        "finder.find(undefined, 1);",
        "finder.find('c', users.find('b', 2).length);",
        "users?.find('d', 3);",
        "users['find'](undefined, 4);",
    ] {
        assert!(text.contains(call), "{call}\n{text}");
    }
    let service = text_of(&plan, "service.ts");
    assert_eq!(
        service
            .matches("find(name: string | undefined, id: number)")
            .count(),
        2
    );
    let later = "main.ts:8 is used here without a call. Look at it yourself";
    assert_eq!(notes(&plan), [later]);
    assert_eq!(sample.errors(&plan), [""; 0]);
}

#[test]
fn a_constructor_changes_with_its_subclasses() {
    let sample = sample("signature-constructor");
    let shown = ["private readonly source: string", "protected limit = 10"];
    assert_eq!(sample.parameters("main.ts", "new |Users").unwrap(), shown);
    let new = [
        add("private readonly cache: boolean", "true"),
        keep(0, "private readonly origin: string"),
        keep(1, "protected limit = 10"),
    ];
    let plan = sample.change("service.ts", "class |Users", &new).unwrap();
    let service = text_of(&plan, "service.ts");
    let list = "\
  constructor(
    private readonly cache: boolean,
    // Where it looks.
    private readonly origin: string,
    protected limit = 10,
  ) {}
";
    assert!(service.contains(list), "{service}");
    assert!(service.contains("super(true, 'admins', 5);"), "{service}");
    // The parameter is a property too, so its uses have the new name.
    assert!(
        service.contains("found + this.origin + this.limit"),
        "{service}"
    );
    assert!(text_of(&plan, "main.ts").contains("new Users(true, 'disk')"));
    assert_eq!((sample.errors(&plan), notes(&plan)), (vec![], vec![]));
}

#[test]
fn a_parameter_gets_another_name_in_the_body() {
    let sample = sample("signature-name");
    let new = [keep(1, "right: number"), keep(0, "left: number")];
    let plan = sample.change("service.ts", "const |add", &new).unwrap();
    let service = text_of(&plan, "service.ts");
    assert!(service.contains("add = (right: number, left: number) => left - right;"));
    assert!(text_of(&plan, "main.ts").contains("add(add(3, 2), 1)"));
    assert_eq!((sample.errors(&plan), notes(&plan)), (vec![], vec![]));
}

#[test]
fn a_function_without_parentheses_gets_them() {
    let sample = sample("signature-arrow");
    let new = [keep(0, "value: number"), add("times = 2", "")];
    let plan = sample.change("service.ts", "const |twice", &new).unwrap();
    assert!(
        text_of(&plan, "service.ts").contains("number = (value: number, times = 2) => value * 2;")
    );
    // Calls may leave it out, so they stay as they are.
    assert_eq!(plan.files.len(), 1);
}

#[test]
fn an_interface_gets_a_question_mark_for_a_default_value() {
    let sample = sample("signature-default");
    let new = [
        keep(0, "id: number"),
        keep(1, "name?: string"),
        add("deep: boolean = false", ""),
    ];
    let plan = sample.change(
        "service.ts",
        "  |find(id: number, name?: string): string {",
        &new,
    );
    let plan = plan.unwrap();
    let service = text_of(&plan, "service.ts");
    assert!(service.contains("find(id: number, name?: string, deep?: boolean): string;"));
    assert!(service.contains("find(id: number, name?: string, deep: boolean = false): string {"));
    assert_eq!(sample.errors(&plan), [""; 0]);
}

#[test]
fn a_list_of_arguments_keeps_its_place() {
    let sample = sample("signature-rest");
    let new = [
        add("title: string", "'t'"),
        keep(0, "first: string"),
        keep(1, "...rest: string[]"),
    ];
    let plan = sample.change("service.ts", "function |all", &new).unwrap();
    let main = text_of(&plan, "main.ts");
    assert!(
        main.contains("all('t', 'a', 'b', 'c'), all('t', ...list)"),
        "{main}"
    );

    let new = [keep(1, "rest: string[]"), keep(0, "first: string")];
    let plan = sample.change("service.ts", "function |all", &new).unwrap();
    let by_hand = "main.ts:10 has arguments for a `...` that moved. Change this call by hand";
    assert_eq!(notes(&plan), [by_hand; 2]);
}

#[test]
fn an_argument_that_does_something_is_noted_when_it_goes() {
    let main = "\
import { save } from './save';
let count = 0;
const next = () => ++count;
save('a', next());
save('b', 1);
";
    let files = [
        (
            "save.ts",
            "export function save(name: string, id: number) { return name; }\n",
        ),
        ("main.ts", main),
    ];
    let sample = Sample::with("signature-effects", &files);
    let plan = sample
        .change("save.ts", "function |save", &[keep(0, "name: string")])
        .unwrap();
    assert!(text_of(&plan, "main.ts").ends_with("save('a');\nsave('b');\n"));
    assert_eq!(notes(&plan), ["main.ts:4 no longer runs next()"]);
}

#[test]
fn a_removed_parameter_that_is_still_used_shows_up_as_an_error() {
    let sample = sample("signature-removed");
    let plan = sample
        .change("service.ts", "const |add", &[keep(0, "one: number")])
        .unwrap();
    let errors = sample.errors(&plan);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("'two'"), "{errors:?}");
}

#[test]
fn some_changes_are_refused() {
    let sample = sample("signature-refused");
    let change = |mark: &str, new: &[_]| refusal(sample.change("service.ts", mark, new));
    let same = [keep(0, "one: number"), keep(1, "two: number")];
    assert!(change("const |add", &same).contains("already has"));
    let new = [
        keep(0, "one: number"),
        keep(1, "two: number"),
        add("three: number", " "),
    ];
    assert!(change("const |add", &new).contains("what those calls pass"));
    assert!(change("const |add", &[keep(0, "one: number"), keep(0, "a")]).contains("two places"));
    assert!(change("const |add", &[keep(0, " ")]).contains("needs a name"));
    assert!(change("return |name", &[]).contains("isn't a function"));
    sample.write("over.ts", "");
    let text = "export function a(b: string): void;\nexport function a(b: number): void;\nexport function a(b: unknown) { void b; }\n";
    let sample = Sample::with("signature-overloads", &[("a.ts", text)]);
    let refused = refusal(sample.change("a.ts", "function |a(b: string)", &[]));
    assert!(refused.contains("overloads"), "{refused}");
}
