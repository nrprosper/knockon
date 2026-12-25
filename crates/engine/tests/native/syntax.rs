use std::fs;
use std::path::{Path, PathBuf};

use knockon_engine::native::NativeEngine;
use knockon_engine::{Cancel, CodeEngine, Kind, Node, Syntax, Version};

use crate::support::start_in;

fn project(name: &str, files: &[(&str, &str)]) -> (PathBuf, NativeEngine) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("tsconfig.json"), "{}").unwrap();
    for (file, text) in files {
        fs::write(root.join(file), text).unwrap();
    }
    let engine = start_in(&root);
    (root, engine)
}

fn read(engine: &NativeEngine, version: &Version, file: PathBuf) -> Option<Syntax> {
    let found = engine.syntax(version, &[file], &Cancel::default());
    found.unwrap().remove(0)
}

const ONE_OF_EACH: &str = "\
import d, { Get as G } from './a'; import * as star from './b'; export { d };
@Dec('x') export class A extends B {
  @Dec() static p = 1; constructor(q: ns.Q) { super(); } get g() { return `t`; } m() {}
}
enum E { One = 'one' }
const o = { a: 1, d, ...rest, ['c']: 2 } satisfies T, l = [x!, ...y, <T>z, (w) as T];
const f = async () => (await a.b['c'](1)) ? `x${v}y${w}z` : new M();
const b = p && q || r ?? s + t;
";

#[test]
fn every_kind_of_node_is_known_by_its_number() {
    let (root, engine) = project("one-of-each", &[("all.ts", ONE_OF_EACH)]);
    let syntax = read(&engine, &Version::default(), root.join("all.ts")).unwrap();
    let nodes: Vec<_> = syntax.root().unwrap().within().collect();
    let holds = |kind: Kind, text: &str| {
        let found = |node: &&Node<'_>| node.kind() == kind && node.text() == text;
        assert!(nodes.iter().any(|node| found(&node)), "{kind:?} {text}");
    };
    holds(Kind::ImportName, "Get as G");
    holds(Kind::ImportStar, "* as star");
    holds(Kind::Export, "export { d };");
    holds(Kind::Decorator, "@Dec('x')");
    holds(Kind::Extends, "extends B");
    holds(Kind::BaseType, "B");
    holds(Kind::Static, "static");
    holds(Kind::Property, "@Dec() static p = 1;");
    holds(Kind::Constructor, "constructor(q: ns.Q) { super(); }");
    holds(Kind::Parameter, "q: ns.Q");
    holds(Kind::TypeName, "ns.Q");
    holds(Kind::QualifiedName, "ns.Q");
    holds(Kind::Getter, "get g() { return `t`; }");
    holds(Kind::Return, "return `t`;");
    holds(Kind::Text, "`t`");
    holds(Kind::Method, "m() {}");
    holds(Kind::Block, "{}");
    holds(Kind::Enum, "enum E { One = 'one' }");
    holds(Kind::EnumMember, "One = 'one'");
    holds(Kind::Assignment, "a: 1");
    holds(Kind::Number, "1");
    holds(Kind::Shorthand, "d");
    holds(Kind::SpreadMember, "...rest");
    holds(Kind::ComputedName, "['c']");
    holds(
        Kind::Satisfies,
        "{ a: 1, d, ...rest, ['c']: 2 } satisfies T",
    );
    holds(Kind::Object, "{ a: 1, d, ...rest, ['c']: 2 }");
    holds(Kind::Array, "[x!, ...y, <T>z, (w) as T]");
    holds(Kind::NotNull, "x!");
    holds(Kind::Spread, "...y");
    holds(Kind::TypeCast, "<T>z");
    holds(Kind::Brackets, "(w)");
    holds(Kind::As, "(w) as T");
    holds(Kind::Await, "await a.b['c'](1)");
    holds(Kind::Call, "a.b['c'](1)");
    holds(Kind::Element, "a.b['c']");
    holds(Kind::Member, "a.b");
    holds(Kind::Template, "`x${v}y${w}z`");
    holds(Kind::TemplateStart, "`x${");
    holds(Kind::TemplatePart, "v}y${");
    holds(Kind::TemplateRest, "}z`");
    holds(Kind::New, "new M()");
    for (kind, text) in [
        (Kind::And, "&&"),
        (Kind::Or, "||"),
        (Kind::IfNull, "??"),
        (Kind::Plus, "+"),
        (Kind::Question, "?"),
    ] {
        holds(kind, text);
    }
    for kind in [
        Kind::Import,
        Kind::Class,
        Kind::Function,
        Kind::Conditional,
        Kind::Binary,
        Kind::VariableStatement,
        Kind::Variables,
        Kind::Variable,
    ] {
        assert!(nodes.iter().any(|node| node.kind() == kind), "{kind:?}");
    }
}

#[test]
fn nodes_know_what_they_hold_and_where_they_are() {
    let text = "// ü\n/** Doc */\n@Dec()\nclass Users {\n  find(id: number, all = '😀') {}\n}\n";
    let (root, engine) = project("node-parts", &[("a.ts", text)]);
    let syntax = read(&engine, &Version::default(), root.join("a.ts")).unwrap();
    let class = syntax.root().unwrap().listed().next().unwrap();
    assert_eq!((class.kind(), class.place()), (Kind::Class, (3, 1)));
    assert_eq!(class.name().unwrap().place(), (4, 7));
    let listed: Vec<_> = class.listed().map(Node::kind).collect();
    assert_eq!(listed, [Kind::Decorator, Kind::Method]);
    let method = class.listed().last().unwrap();
    let names: Vec<_> = method.listed().filter_map(Node::name).collect();
    let names: Vec<_> = names.into_iter().map(Node::text).collect();
    assert_eq!(names, ["id", "all"]);
    let wide = method.within().find(|node| node.kind() == Kind::Text);
    assert_eq!(wide.unwrap().text(), "'😀'");
    assert_eq!(method.parent().unwrap().index(), class.index());
}

#[test]
fn names_lead_to_what_they_stand_for_in_each_version() {
    let main = "import { Shop as S, limit } from './barrel';\nimport { gone } from './gone';\n";
    let files = [
        ("shop.ts", "export class Shop {}\nexport const limit = 5;\n"),
        ("other.ts", "\n\nexport class Shop {}\n"),
        ("barrel.ts", "export { Shop, limit } from './shop';\n"),
        ("main.ts", main),
    ];
    let (root, engine) = project("origins", &files);
    let origins = |version: &Version| {
        let offset = |name: &str| u32::try_from(main.find(name).unwrap()).unwrap();
        let offsets = ["S,", "limit", "gone"].map(offset).to_vec();
        let names = [(root.join("main.ts"), offsets)];
        let found = engine.origins(version, &names, &Cancel::default());
        let found = found.unwrap().remove(0).into_iter().map(|origin| {
            let origin = origin?;
            let syntax = read(&engine, version, origin.file.clone())?;
            let file = origin.file.file_name()?.to_str()?.to_owned();
            let (line, _) = syntax.node(origin.node)?.name()?.place();
            Some(format!("{} {file}:{line}", origin.name))
        });
        found.collect::<Vec<_>>()
    };
    let (shop, limit) = (Some("Shop shop.ts:1"), Some("limit shop.ts:2"));
    let now = origins(&Version::default());
    assert_eq!(
        now.iter().map(Option::as_deref).collect::<Vec<_>>(),
        [shop, limit, None]
    );

    let barrel = "export { Shop } from './other';\nexport { limit } from './shop';\n";
    let version = Version {
        texts: [(root.join("barrel.ts"), barrel.to_owned())].into(),
        missing: Vec::new(),
    };
    let then = origins(&version);
    let shop = Some("Shop other.ts:3");
    assert_eq!(
        then.iter().map(Option::as_deref).collect::<Vec<_>>(),
        [shop, limit, None]
    );
}
