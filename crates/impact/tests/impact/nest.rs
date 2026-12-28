use knockon_protocol::ImpactScope;

use crate::support::Project;

const APP: &str = "\
import { Controller, Get, Injectable, Module, Post, UseGuards } from '@nestjs/common';
import { NestFactory } from '@nestjs/core';
import { Signed } from './signed';
import { Prices } from './prices';
@Controller('shop')
export class Shop {
  constructor(private readonly prices: Prices) {}
  @Get(':id') find() { return this.prices.of(1); }
  @UseGuards(Signed) @Post() buy() { return 1; }
}
@Module({ controllers: [Shop], providers: [Prices] })
export class AppModule {}
NestFactory.create(AppModule);
";

const SIGNED: &str = "\
import { isKnown } from './known';
export class Signed {
  canActivate() { return isKnown(); }
}
export class Other { run() { return 1; } }
";

const TESTS: &str = "\
declare const it: any, request: any, app: any;
it('finds one', () => request(app).get('/shop/1?full=1').expect(200));
it('finds some', () => { const id = 2; return request(app).get(`/shop/${id}`); });
it('buys', () => request(app)
  .post('/shop')
  .send({}));
it('asks for something else', () => request(app).get('/shops/1'));
";

fn shop(name: &str) -> Project {
    let files = [
        ("app.ts", APP),
        ("signed.ts", SIGNED),
        (
            "known.ts",
            "export function isKnown() {\n  return true;\n}\n",
        ),
        (
            "prices.ts",
            "export class Prices {\n  of(id: number) {\n    return id;\n  }\n}\n",
        ),
        ("test/shop.spec.ts", TESTS),
    ];
    Project::with(name, &files)
}

#[test]
fn a_change_reaches_routes_and_the_tests_that_ask_for_them() {
    let project = shop("nest-routes");
    project.replace("prices.ts", "return id;", "return id + 1;");
    let found = project.impact();
    assert_eq!(found.routes, ["GET /shop/:id"]);
    assert_eq!(found.tests, ["finds one", "finds some"]);
}

#[test]
fn a_change_behind_a_guard_reaches_its_routes() {
    let project = shop("nest-guards");
    project.replace("known.ts", "return true;", "return !!1;");
    let found = project.impact();
    assert_eq!(found.routes, ["POST /shop"]);
    assert_eq!(found.tests, ["buys"]);
    project.git(&["checkout", "--quiet", "."]);
    project.changed("known.ts");
    project.replace("signed.ts", "run() { return 1; }", "run() { return 2; }");
    assert_eq!(project.impact().routes, [""; 0]);
}

#[test]
fn what_an_app_loses_is_reported_in_every_scope() {
    let project = shop("nest-lost");
    project.replace("app.ts", "@UseGuards(Signed) ", "");
    project.replace("app.ts", "Get(':id')", "Get('one/:id')");
    project.git(&["add", "--all"]);
    project.replace("app.ts", ", providers: [Prices]", "");
    // The staged version still has the provider.
    let lost = ["GET /shop/:id []", "POST /shop [Signed]"];
    let staged = project.impact_of(ImpactScope::Staged);
    assert_eq!(
        (staged.lost_routes, staged.missing.len()),
        (lost.map(str::to_owned).to_vec(), 0)
    );
    let all = project.impact();
    assert_eq!(all.lost_routes, lost);
    assert_eq!(all.missing, ["app.ts:7 Shop needs Prices in AppModule"]);
}

#[test]
fn an_import_taken_out_of_a_module_is_a_change_to_it() {
    let common = "import { Injectable, Module } from '@nestjs/common';\n";
    let users = "@Injectable()\nexport class Users {}\n\
                 @Module({ providers: [Users], exports: [Users] })\nexport class UsersModule {}\n";
    let orders = "import { Users, UsersModule } from './users';\n@Injectable()\nexport class Orders {\n  \
                  constructor(users: Users) {}\n}\n@Module({\n  imports: [UsersModule],\n  \
                  providers: [Orders],\n})\nexport class OrdersModule {}\n";
    let files = [
        ("users.ts", &*format!("{common}{users}")),
        ("orders.ts", &*format!("{common}{orders}")),
    ];
    let project = Project::with("nest-imports", &files);
    project.replace("orders.ts", "  imports: [UsersModule],\n", "");
    let found = project.impact();
    assert_eq!(found.touches, ["changed OrdersModule"]);
    assert_eq!(
        found.missing,
        ["orders.ts:5 Orders needs Users in OrdersModule"]
    );
}
