use crate::support::{Project, providers};

const COMMON: &str = "import { DynamicModule, Global, Inject, Injectable, Module, forwardRef } from '@nestjs/common';\n";

#[test]
fn lists_are_followed_wherever_they_are_built() {
    let app = "\
import { Lists, Extra, Late, Base, Turned, Off } from './lists';
import { more } from './more';
const isOn = process.env.ON === 'yes';
const all = [Base, ...Lists, ...(isOn ? [Turned] : []), isOn && Off];
all.push(Late);
const joined = all.concat(more());
@Module({ providers: joined, exports: [...Lists] })
export class AppModule {}
";
    let lists = "\
export class Base {}
export class One {}
export class Two {}
export class Late {}
export class Turned {}
export class Off {}
export class Extra {}
export const Lists = [One, Two];
";
    let more = "\
import { Extra } from './lists';
export function more() {
  const inside = [Extra];
  return inside;
}
";
    let app = [COMMON, app].concat();
    let files = [
        ("app.ts", app.as_str()),
        ("lists.ts", lists),
        ("more.ts", more),
    ];
    let nest = Project::with("lists", &files).read();
    assert_eq!(
        providers(&nest),
        [
            "AppModule: Base = Base",
            "AppModule: Extra = Extra",
            "AppModule: Late = Late",
            "AppModule: Off = Off",
            "AppModule: One = One, exported",
            "AppModule: Turned = Turned",
            "AppModule: Two = Two, exported",
        ]
    );
    assert!(!nest.modules[0].is_partial);
}

#[test]
fn what_only_a_running_app_knows_is_marked() {
    let app = "\
declare const load: () => any[];
@Module({ providers: load() }) export class Loaded {}
@Module({ imports: [require('./other').Other] }) export class Required {}
let list = [];
list = load();
@Module({ controllers: list }) export class Changed {}
@Module({ providers: [] }) export class Plain {}
";
    let app = [COMMON, app].concat();
    let nest = Project::with("partial", &[("app.ts", &app)]).read();
    let partial: Vec<_> = nest
        .modules
        .iter()
        .map(|module| (module.name.as_str(), module.is_partial))
        .collect();
    assert_eq!(
        partial,
        [
            ("Changed", true),
            ("Loaded", true),
            ("Plain", false),
            ("Required", true)
        ]
    );
}

#[test]
fn dynamic_modules_and_every_kind_of_provider_are_connected() {
    let database = "\
import { Options, URL, Clock, SystemClock } from './parts';
@Injectable() export class Pool { constructor(@Inject(URL) url: string, readonly clock: Clock) {} }
@Global()
@Module({ providers: [{ provide: Clock, useClass: SystemClock }], exports: [Clock] })
export class DatabaseModule {
  static forRoot(options: Options): DynamicModule {
    return {
      module: DatabaseModule,
      providers: [Pool, { provide: URL, useValue: options.url }],
      exports: [Pool],
    };
  }
}
";
    let parts = "\
export interface Options { url: string }
export const URL = Symbol('url');
export abstract class Clock { abstract now(): number }
export class SystemClock extends Clock { now() { return 1; } }
";
    let app = "\
import { DatabaseModule, Pool } from './database';
import { Clock } from './parts';
@Injectable() export class Cats { constructor(readonly pool: Pool, @Inject(forwardRef(() => Dogs)) readonly dogs: any) {} }
@Injectable() export class Dogs { @Inject() clock: Clock; }
@Injectable() export class Puppies extends Dogs {}
@Module({
  imports: [DatabaseModule.forRoot({ url: 'x' })],
  providers: [
    Cats,
    Dogs,
    Puppies,
    { provide: 'made', useFactory: (dogs: Dogs) => dogs, inject: [Dogs, { token: 'gone', optional: true }] },
    { provide: 'alias', useExisting: Cats },
  ],
})
export class AppModule {}
";
    let (database, app) = ([COMMON, database].concat(), [COMMON, app].concat());
    let files = [
        ("database.ts", database.as_str()),
        ("parts.ts", parts),
        ("app.ts", &app),
    ];
    let project = Project::with("dynamic", &files);
    let nest = project.read();
    assert_eq!(
        providers(&nest),
        [
            "AppModule: Cats = Cats, for alias",
            "AppModule: Dogs = Dogs, for Cats and made",
            "AppModule: Puppies = Puppies",
            "AppModule: alias = useExisting Cats",
            "AppModule: made = useFactory",
            "DatabaseModule: Clock = SystemClock, exported, for Dogs and Pool and Puppies",
            "DatabaseModule: Pool = Pool, exported, for Cats",
            "DatabaseModule: URL = useValue, for Pool",
        ]
    );
    assert_eq!(project.missing(&nest.missing()), [""; 0]);
}

#[test]
fn a_project_without_nest_gives_nothing() {
    let nest = Project::with("plain", &[("a.ts", "export const a = 1;\n")]).read();
    assert_eq!(nest, knockon_nest::Nest::default());
}
