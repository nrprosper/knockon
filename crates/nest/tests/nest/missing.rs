use knockon_nest::Nest;

use crate::support::Project;

const APP: &str = "\
import { Controller, Global, Inject, Injectable, Module, Optional, UseGuards } from '@nestjs/common';
import { NestFactory, Reflector } from '@nestjs/core';
@Injectable() export class Users {}
@Injectable() export class Mail { constructor(readonly users: Users) {} }
@Injectable() export class Signed { constructor(readonly users: Users, readonly reflector: Reflector) {} }
@Controller() @UseGuards(Signed) export class Home { constructor(@Optional() readonly mail: Mail) {} }
@Module({ providers: [Users], exports: [Users] }) export class UsersModule {}
@Module({ imports: [UsersModule], exports: [UsersModule] }) export class SharedModule {}
@Module({ imports: [SharedModule], providers: [Mail], controllers: [Home] }) export class MailModule {}
@Module({ providers: [Mail] }) export class UnusedModule {}
@Module({ imports: [MailModule] }) export class AppModule {}
NestFactory.create(AppModule);
";

fn missing(name: &str, old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let project = Project::with(name, &[("app.ts", APP)]);
    let before: Nest = project.read();
    assert_eq!(project.missing(&before.missing()), [""; 0]);
    let after = project.read_with("app.ts", old, new);
    let since = after.missing_since(&before);
    (project.missing(&after.missing()), project.missing(&since))
}

const BOTH: [&str; 2] = [
    "app.ts:4 Mail needs Users in MailModule",
    "app.ts:5 Signed needs Users in MailModule",
];

#[test]
fn a_module_on_the_way_can_stop_exporting() {
    let (all, new) = missing("shared", "exports: [UsersModule] }", "}");
    assert_eq!(
        (all.as_slice(), new.as_slice()),
        (&BOTH.map(str::to_owned)[..], &BOTH.map(str::to_owned)[..])
    );
}

#[test]
fn a_global_module_needs_no_import() {
    let both = [
        "@Module({ imports: [MailModule] })",
        "@Global() @Module({ providers: [Users], exports: [Users] })",
    ];
    let app = APP
        .replace("imports: [SharedModule], ", "")
        .replace("@Module({ providers: [Users], exports: [Users] })", both[1])
        .replace(both[0], "@Module({ imports: [MailModule, UsersModule] })");
    let project = Project::with("global", &[("app.ts", &app)]);
    assert_eq!(project.missing(&project.read().missing()), [""; 0]);
    let after = project.read_with("app.ts", "[MailModule, UsersModule]", "[MailModule]");
    assert_eq!(project.missing(&after.missing()), BOTH);
}

#[test]
fn nothing_is_claimed_when_a_module_is_partly_unknown() {
    let (all, new) = missing(
        "unknown",
        "imports: [SharedModule]",
        "imports: [require('./x').X]",
    );
    assert_eq!((all.len(), new.len()), (0, 0));
    let (all, _) = missing(
        "unknown-list",
        "providers: [Mail],",
        "providers: [Mail, ...rest()],",
    );
    assert_eq!(all.len(), 0);
}

#[test]
fn a_library_may_have_a_token_unless_the_app_had_it_itself() {
    let app = "\
import { Inject, Injectable, Module } from '@nestjs/common';
import { ConfigModule } from '@nestjs/config';
import { NestFactory } from '@nestjs/core';
@Injectable() export class Store { constructor(@Inject('url') url: string, @Inject('key') key: string) {} }
@Module({
  imports: [ConfigModule.forRoot()],
  providers: [Store, { provide: 'url', useValue: 'x' }],
})
export class AppModule {}
NestFactory.create(AppModule);
";
    let project = Project::with("library", &[("app.ts", app)]);
    let before = project.read();
    assert_eq!(before.missing(), []);
    let after = project.read_with("app.ts", ", { provide: 'url', useValue: 'x' }", "");
    assert_eq!(after.missing(), []);
    let new = project.missing(&after.missing_since(&before));
    assert_eq!(new, ["app.ts:4 Store needs url in AppModule"]);
}
