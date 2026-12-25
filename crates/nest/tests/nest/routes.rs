use crate::support::{Project, routes};

#[test]
fn paths_guards_and_decorators_are_read_the_way_nest_does() {
    let controller = "\
import { All, Controller, Delete, Get, Post, UseGuards, Version, applyDecorators, VERSION_NEUTRAL, SetMetadata } from '@nestjs/common';
import * as nest from '@nestjs/common';
import { MessagePattern, EventPattern } from '@nestjs/microservices';
import { AuthGuard } from '@nestjs/passport';
import { paths, Area } from './paths';
import { Audit, Limit } from './guards';

export const Admin = () => applyDecorators(UseGuards(Audit), SetMetadata('admin', true));
const Public = SetMetadata('public', true);

export abstract class Crud {
  @Get() list() {}
  @Delete(':id') remove() {}
}

@Controller({ path: [paths.cats, `${Area.Old}/cats`], version: ['2', VERSION_NEUTRAL] })
@Admin()
export class CatsController extends Crud {
  @Public
  @Get(['', 'all'])
  list() {}

  @Post(process.env.NAME)
  @UseGuards(AuthGuard('jwt'), new Limit(5))
  @Version('3')
  create() {}
}

@nest.Controller('health')
export class HealthController {
  @All('live' + '/now') live() {}
  @MessagePattern({ cmd: 'sum' }) sum() {}
  @EventPattern('created') created() {}
  helper() {}
}

@Controller()
export class LostController {
  @Get('/lost') lost() {}
}
";
    let files = [
        ("cats.ts", controller),
        (
            "paths.ts",
            "export const paths = { cats: 'cats' } as const;\nexport enum Area { Old = 'old' }\n",
        ),
        (
            "guards.ts",
            "export class Audit {}\nexport class Limit { constructor(n: number) {} }\nexport class Everyone {}\n",
        ),
        (
            "app.ts",
            "\
import { Module } from '@nestjs/common';
import { APP_GUARD } from '@nestjs/core';
import { CatsController, HealthController } from './cats';
import { Everyone } from './guards';
@Module({
  controllers: [CatsController, HealthController],
  providers: [{ provide: APP_GUARD, useClass: Everyone }],
})
export class AppModule {}
",
        ),
        (
            "setup.ts",
            "\
import { VersioningType } from '@nestjs/common';
export function setUp(app: any) {
  app.setGlobalPrefix('/api', { exclude: ['health/*path'] });
  app.enableVersioning({ type: VersioningType.URI, defaultVersion: '1' });
}
",
        ),
        (
            "main.ts",
            "\
import { NestFactory } from '@nestjs/core';
import { AppModule } from './app';
import { setUp } from './setup';
async function start() {
  const app = await NestFactory.create(AppModule);
  setUp(app);
  await app.listen(3000);
}
start();
",
        ),
        (
            "script.ts",
            "\
import { NestFactory } from '@nestjs/core';
import { AppModule } from './app';
NestFactory.create(AppModule).then((app) => app.get('x'));
",
        ),
    ];
    let project = Project::with("routes", &files);
    let nest = project.read();
    let cats = "CatsController";
    assert_eq!(
        routes(&nest),
        [
            "ALL /v1/health/live/now HealthController.live [Everyone]".to_owned(),
            format!("DELETE /api/cats/:id {cats}.remove [Everyone, Audit]"),
            format!("DELETE /api/old/cats/:id {cats}.remove [Everyone, Audit]"),
            format!("DELETE /api/v2/cats/:id {cats}.remove [Everyone, Audit]"),
            format!("DELETE /api/v2/old/cats/:id {cats}.remove [Everyone, Audit]"),
            "EVENT created HealthController.created [Everyone]".to_owned(),
            format!("GET /api/cats {cats}.list [Everyone, Audit]"),
            format!("GET /api/cats/all {cats}.list [Everyone, Audit]"),
            format!("GET /api/old/cats {cats}.list [Everyone, Audit]"),
            format!("GET /api/old/cats/all {cats}.list [Everyone, Audit]"),
            format!("GET /api/v2/cats {cats}.list [Everyone, Audit]"),
            format!("GET /api/v2/cats/all {cats}.list [Everyone, Audit]"),
            format!("GET /api/v2/old/cats {cats}.list [Everyone, Audit]"),
            format!("GET /api/v2/old/cats/all {cats}.list [Everyone, Audit]"),
            "GET /lost LostController.lost []".to_owned(),
            "MESSAGE { cmd: 'sum' } HealthController.sum [Everyone]".to_owned(),
            format!("POST /api/v3/cats/… {cats}.create [Everyone, Audit, AuthGuard('jwt'), Limit]"),
            format!(
                "POST /api/v3/old/cats/… {cats}.create [Everyone, Audit, AuthGuard('jwt'), Limit]"
            ),
        ]
    );
    let lost = nest
        .routes
        .iter()
        .find(|route| route.path == "/lost")
        .unwrap();
    assert_eq!(lost.module, None);
}

#[test]
fn a_router_module_adds_its_paths() {
    let app = "\
import { Controller, Get, Module } from '@nestjs/common';
import { NestFactory, RouterModule } from '@nestjs/core';
@Controller('users') export class Users { @Get() all() {} }
@Controller('stats') export class Stats { @Get() all() {} }
@Module({ controllers: [Stats] }) export class StatsModule {}
@Module({ controllers: [Users] }) export class UsersModule {}
@Module({
  imports: [UsersModule, StatsModule, RouterModule.register([
    { path: 'admin', module: UsersModule, children: [{ path: 'deep', module: StatsModule }] },
  ])],
})
export class AppModule {}
NestFactory.create(AppModule);
";
    let project = Project::with("router", &[("app.ts", app)]);
    assert_eq!(
        routes(&project.read()),
        [
            "GET /admin/deep/stats Stats.all []",
            "GET /admin/users Users.all []",
        ]
    );
}

const SHOP: &str = "\
import { Controller, Get, Module, Post, UseGuards } from '@nestjs/common';
import { NestFactory } from '@nestjs/core';
export class Signed {}
@Controller('shop') export class Shop {
  @Get(':id') find() {}
  @UseGuards(Signed) @Post() buy() {}
}
@Module({ controllers: [Shop] }) export class ShopModule {}
@Module({ imports: [ShopModule] }) export class AppModule {}
NestFactory.create(AppModule);
";

fn lost(name: &str, old: &str, new: &str) -> Vec<String> {
    let project = Project::with(name, &[("app.ts", SHOP)]);
    let before = project.read();
    let after = project.read_with("app.ts", old, new);
    let lost = after.lost_since(&before).into_iter();
    lost.map(|route| {
        let place = project.short(&route.location);
        format!(
            "{} {} {place} [{}]",
            route.method,
            route.path,
            route.guards.join(", ")
        )
    })
    .collect()
}

#[test]
fn routes_and_guards_that_go_away_are_noticed() {
    assert_eq!(
        lost("moved", "Get(':id')", "Get('one/:id')"),
        ["GET /shop/:id app.ts:5 []"]
    );
    assert_eq!(lost("renamed", "Get(':id')", "Get(':shopId')"), [""; 0]);
    assert_eq!(
        lost("open", "@UseGuards(Signed) ", ""),
        ["POST /shop app.ts:6 [Signed]"]
    );
    let both = ["POST /shop app.ts:6 []", "GET /shop/:id app.ts:5 []"];
    assert_eq!(lost("forgotten", "imports: [ShopModule]", ""), both);
    assert_eq!(
        lost("hidden", "[ShopModule]", "[require('./shop').ShopModule]"),
        [""; 0]
    );
}
