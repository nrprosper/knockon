use std::path::Path;

use knockon_run::read_packages;

use crate::project::Project;

#[test]
fn reads_scripts_in_their_order_with_the_right_package_manager() {
    let project = Project::new(&[
        ("apps/web/package.json", r#"{"scripts": {"dev": "next"}}"#),
        ("apps/web/yarn.lock", ""),
        (
            "apps/api/package.json",
            r#"{"name": "@shop/api", "scripts": {"start": "nest start", "build": "nest build"}}"#,
        ),
        (
            "package.json",
            r#"{"packageManager": "pnpm@11.2.0", "scripts": {"lint": "eslint ."}}"#,
        ),
        ("src/users.ts", ""),
    ]);
    let packages = read_packages(&project.root, &project.files);
    let folders: Vec<_> = packages.iter().map(|package| &package.folder).collect();
    assert_eq!(folders, ["", "apps/api", "apps/web"].map(Path::new));

    let [root, api, web] = packages.as_slice() else {
        panic!("{packages:?}");
    };
    assert_eq!(api.name.as_deref(), Some("@shop/api"));
    let names: Vec<_> = api.scripts.iter().map(|script| &script.name).collect();
    assert_eq!(names, ["start", "build"]);

    let shown = |package: &knockon_run::Package| {
        let program = package.program(&project.root, &package.scripts[0]);
        (program.shown, program.folder)
    };
    assert_eq!(shown(root), ("pnpm run lint".into(), project.root.clone()));
    let folder = project.root.join("apps/api");
    assert_eq!(shown(api), ("pnpm run start".into(), folder));
    let folder = project.root.join("apps/web");
    assert_eq!(shown(web), ("yarn run dev".into(), folder));
}

#[test]
fn a_broken_file_says_why_and_the_others_still_work() {
    let project = Project::new(&[
        ("package.json", r#"{"scripts": {"dev": "node ."}}"#),
        ("broken/package.json", "{"),
    ]);
    let packages = read_packages(&project.root, &project.files);
    assert_eq!(packages[0].scripts.len(), 1);
    assert_eq!(packages[0].problem, None);
    assert!(packages[1].problem.is_some());
    let npm = packages[0].program(&project.root, &packages[0].scripts[0]);
    assert_eq!(npm.shown, "npm run dev");
}
