A tiny notes service used as a fixture.
> What are the parts, and which one leans on which? -> g-areas-error
> What happens when the program runs? -> g-request-main
> Which names will I meet everywhere? -> g-core-NotesError
> What notices when I change `NotesError`? -> g-core-NotesError
> Which file of `validate` do I read first? -> g-validate-src-lib-rs

~ What happens when `main` runs? (Follow a request)
  src-main-rs -> src-main-rs: starts here
  src-main-rs -> src-app-rs: handle_request
  src-app-rs -> src-router-rs: dispatch
  src-router-rs -> src-handler-rs: create_note
  src-handler-rs -> src-service-rs: NoteService::create
  src-service-rs -> src-store-rs: MemoryStore::save
  src-store-rs -> src-validate-rs: check_title
  src-validate-rs <- src-main-rs: the results travel back

# The lay of the land
Know the five parts and which one leans on which.
Name every part of this codebase; Say what a change to one of them can reach

## Error [g-areas-error] 1.5 min

The parts used most are `NotesError` {1} and `NotesError::fmt` {2}.
It uses nothing else here, and **Service**, **Store** and **Validate** use it.
{1} src/error.rs:4-10 enum
{2} src/error.rs:13-21 method
read src/error.rs:4-10 enum
read src/error.rs:13-21 method
? Click an area that uses **Error**.
  service
  store
  validate
  hint: Amber marks what uses the selected area.
  = **Service**, **Store** and **Validate** do. A change here reaches all of them.
  see src/handler.rs:6-6 Service uses it here
  see src/store.rs:38-38 Store uses it here

## Validate [g-areas-validate] 1.5 min

The part used most is `check_title` {1}.
It uses **Error**, and **Store** and **Tests** use it.
{1} src/validate.rs:6-15 function
read src/validate.rs:6-15 function
? Click the file that defines `check_title`.
  src/validate.rs
  hint: It is in the Validate layer.
  = A function called `check_title` is defined in `src/validate.rs`.
  see src/validate.rs:6-15 defined here

## Service [g-areas-service] 1.5 min

The parts used most are `handle_request` {1}, `Note` {2} and `Request` {3}.
It uses **Error** and **Store**, and **Tests** uses it.
{1} src/app.rs:7-16 function
{2} src/model.rs:2-6 struct
{3} src/model.rs:9-13 struct
read src/app.rs:7-16 function
read src/model.rs:2-6 struct
read src/model.rs:9-13 struct
? Click the file that defines `handle_request`.
  src/app.rs
  hint: It is in the Service layer.
  = A function called `handle_request` is defined in `src/app.rs`.
  see src/app.rs:7-16 defined here

## Store [g-areas-store] 1.5 min

The parts used most are `MemoryStore::save` {1}, `Store` {2} and `MemoryStore` {3}.
It uses **Error** and **Validate**, and **Service** uses it.
{1} src/store.rs:26-36 method
{2} src/store.rs:8-11 trait
{3} src/store.rs:14-17 struct
read src/store.rs:26-36 method
read src/store.rs:8-11 trait
read src/store.rs:14-17 struct
? Click the file that defines `MemoryStore::save`.
  src/store.rs
  hint: It is in the Store layer.
  = A method called `MemoryStore::save` is defined in `src/store.rs`.
  see src/store.rs:26-36 defined here

## Tests [g-areas-tests] 1.5 min

Two files {1}. Nothing else uses what is in them.
It uses **Service** and **Validate**. Nothing uses it, so it can change freely.
{1} tests/flow.rs:1-35 the whole file
read tests/flow.rs:1-35 the whole file
? Click an area that nothing else uses.
  tests
  = No other area leans on it, so a change there stays there.

# Follow a request
Follow the calls from `main` down to `check_title`, and back.
Name the seven files a request passes; Say which function hands over to which; Find each of them on the map

## It starts in `main` [g-request-main] 1.5 min
The program begins in `main.rs`.
Every run begins here. `main` is a function in `main.rs` {1}, and nothing else in this codebase calls it.
{1} src/main.rs:4-8 the program starts here
read src/main.rs:4-8 `main`
read src/main.rs:6-6 hands over to `handle_request` (0.85)
idea: Macro call, line 7
? Click the line where `main` calls `handle_request`.
  line 6
  hint: Look for `handle_request` followed by a bracket.
  = The call is on line 6 of `main.rs`.
  see src/main.rs:6-6 `main` calls `handle_request` (0.85)

## `main` calls `handle_request` [g-request-handle_request] 2 min
Builds the service and handles one request, turning errors into a 400 response.
`main` has just called `handle_request` {1}. It is a function of ten lines in `app.rs`.
Outside this trail, it is called only by four tests.
deep: This call is not certain. It was worked out from the code, with a score of 0.85. Every call in this codebase is marked this way, so check it against the code when it matters.
{1} src/app.rs:7-16 you are here (0.85)
read src/app.rs:7-16 `handle_request`
read src/app.rs:9-9 hands over to `dispatch` (0.85)
idea: Pattern matching, line 9
? Read the code. Which of these does `handle_request` call? Choose all that it does.
  [ ] `Request::build`
  [ ] `show_note`
  [x] `dispatch`
  [x] `NoteService::with_store`
  hint: Every call is somewhere in the marked lines.
  = `dispatch` is called on line 9. `NoteService::with_store` is called on line 8.
  see src/app.rs:9-9 calls `dispatch` (0.85)
  see src/app.rs:8-8 calls `NoteService::with_store` (0.8)

## `handle_request` calls `dispatch` [g-request-dispatch] 1.5 min
A function of 13 lines in `router.rs`.
`handle_request` has just called `dispatch` {1}. It is a function of 13 lines in `router.rs`.
Nothing else calls it.
{1} src/router.rs:7-19 you are here (0.85)
read src/router.rs:7-19 `dispatch`
read src/router.rs:9-9 hands over to `create_note` (0.85)
idea: Generics, line 7
? The next call goes to `create_note`. Click the file you expect it in.
  src/handler.rs
  hint: It is in the Service layer.
  = A function called `create_note` is defined in `src/handler.rs`.
  see src/handler.rs:6-15 defined here

## `dispatch` calls `create_note` [g-request-create_note] 1.5 min
A function of ten lines in `handler.rs`.
`dispatch` has just called `create_note` {1}. It is a function of ten lines in `handler.rs`.
Nothing else calls it.
{1} src/handler.rs:6-15 you are here (0.85)
read src/handler.rs:6-15 `create_note`
read src/handler.rs:10-10 hands over to `NoteService::create` (0.8)
idea: The ? operator, line 10
? Click the line where `create_note` calls `NoteService::create`.
  line 10
  hint: Look for `create` followed by a bracket.
  = The call is on line 10 of `handler.rs`.
  see src/handler.rs:10-10 `create_note` calls `NoteService::create` (0.8)

## `create_note` calls `NoteService::create` [g-request-NoteService-create] 1.5 min
A method of three lines in `service.rs`.
`create_note` has just called `NoteService::create` {1}. It is a method of three lines, and it belongs to `NoteService`.
Nothing else calls it.
{1} src/service.rs:15-17 you are here (0.8)
read src/service.rs:15-17 `NoteService::create`
read src/service.rs:16-16 hands over to `MemoryStore::save` (0.8)
? Click the line where `NoteService::create` calls `MemoryStore::save`.
  line 16
  hint: Look for `save` followed by a bracket.
  = The call is on line 16 of `service.rs`.
  see src/service.rs:16-16 `NoteService::create` calls `MemoryStore::save` (0.8)

## `NoteService::create` calls `MemoryStore::save` [g-request-MemoryStore-save] 1.5 min
A method of 11 lines in `store.rs`.
`NoteService::create` has just called `MemoryStore::save` {1}. It is a method of 11 lines, and it belongs to `MemoryStore`.
Nothing else calls it.
{1} src/store.rs:26-36 you are here (0.8)
read src/store.rs:26-36 `MemoryStore::save`
read src/store.rs:27-27 hands over to `check_title` (0.85)
? Read the code. Which of these does `MemoryStore::save` call?
  [x] `check_title`
  [ ] `MemoryStore::load`
  [ ] `Store::load`
  [ ] `MemoryStore::empty`
  hint: Every call is somewhere in the marked lines.
  = `check_title` is called on line 27.
  see src/store.rs:27-27 calls `check_title` (0.85)

## `MemoryStore::save` calls `check_title` [g-request-check_title] 1.5 min
Leaf of the request flow: pure, calls nothing else in the crate.
`MemoryStore::save` has just called `check_title` {1}. It is a function of ten lines in `validate.rs`.
Outside this trail, it is called only by two tests.
It calls nothing else in this codebase, so this is as deep as the trail goes.
{1} src/validate.rs:6-15 you are here (0.85)
read src/validate.rs:6-15 `check_title`
? Which of these call `check_title`? Choose all that do.
  [x] `MemoryStore::save`
  [ ] `create_flow_reaches_the_store`
  [ ] `empty_title_is_a_400`
  [x] `check_title_accepts_short_titles`
  = `MemoryStore::save` calls it on line 27 of `store.rs`. `check_title_accepts_short_titles` calls it on line 20 of `flow.rs`.
  see src/store.rs:27-27 `MemoryStore::save` calls it (0.85)
  see tests/flow.rs:20-20 `check_title_accepts_short_titles` calls it (0.85)

## And back up again [g-request-back] 1.5 min
Each call returns to its caller, and the answer changes shape on the way.
Every call on this trail returns to the one before it. `check_title` gives back `Result<(), NotesError>` {1}, and by the time it reaches `handle_request` it has become `Response`.
{1} src/validate.rs:6-15 the deepest answer
read src/validate.rs:6-15 gives back `Result<(), NotesError>`
read src/store.rs:26-36 gives back `Result<Note, NotesError>`
read src/service.rs:15-17 gives back `Result<Note, NotesError>`
read src/handler.rs:6-15 gives back `Result<Response, NotesError>`
read src/router.rs:7-19 gives back `Result<Response, NotesError>`
read src/app.rs:7-16 gives back `Response`
? Put the calls in order, from the first to the last.
  [ ] `main`
  [ ] `handle_request`
  [ ] `dispatch`
  [ ] `create_note`
  [ ] `NoteService::create`
  [ ] `MemoryStore::save`
  = This is the order in which they are called. The answers come back in the opposite order.
  see src/main.rs:6-6 `main` calls `handle_request` (0.85)
  see src/app.rs:9-9 `handle_request` calls `dispatch` (0.85)
  see src/router.rs:9-9 `dispatch` calls `create_note` (0.85)
  see src/handler.rs:10-10 `create_note` calls `NoteService::create` (0.8)
  see src/service.rs:16-16 `NoteService::create` calls `MemoryStore::save` (0.8)

# Core ideas
Meet the names that the rest of the code is built from.
Say what `NotesError`, `Note` and `Request` are for; Find where each one is defined

## `NotesError` [g-core-NotesError] 1.5 min
An enum with five variants, used by five other files.
`NotesError` is an enum in `error.rs` {1}. It has five variants: `EmptyTitle`, `TitleTooLong`, `NotFound`, `UnknownRoute` and `BadId`.
Five other files use it, most of all `store.rs` and `handler.rs`.
{1} src/error.rs:4-10 enum
read src/error.rs:4-10 the definition
read src/handler.rs:9-9 used in `handler.rs`
read src/handler.rs:17-17 used in `handler.rs`
? Which of these files use `NotesError`? Choose all that do.
  [x] `router.rs`
  [x] `handler.rs`
  [ ] `model.rs`
  [ ] `main.rs`
  = `handler.rs` names it on line 9. `router.rs` names it on line 7.
  see src/handler.rs:9-9 `handler.rs` uses it
  see src/router.rs:7-7 `router.rs` uses it

## `Note` [g-core-Note] 1.5 min
A struct, used by two other files.
`Note` is a struct in `model.rs` {1}.
Two other files use it, most of all `store.rs` and `service.rs`.
{1} src/model.rs:2-6 struct
read src/model.rs:2-6 the definition
read src/service.rs:15-15 used in `service.rs`
read src/service.rs:19-19 used in `service.rs`
? Click a file that uses `Note`.
  src/service.rs
  src/store.rs
  hint: Look in the Service or the Store layer.
  = Two files would have been right: `service.rs` and `store.rs`.
  see src/service.rs:15-15 `service.rs` uses it
  see src/store.rs:16-16 `store.rs` uses it

## `Request` [g-core-Request] 1.5 min
A struct with one method, used by five other files.
`Request` is a struct in `model.rs` {1}. It has one method: `build`.
Five other files use it, most of all `app.rs` and `handler.rs`.
{1} src/model.rs:9-13 struct
read src/model.rs:9-13 the definition
read src/main.rs:2-2 used in `main.rs`
read tests/flow.rs:2-2 used in `flow.rs`
? Which of these files use `Request`? Choose all that do.
  [x] `main.rs`
  [ ] `validate.rs`
  [ ] `error.rs`
  [x] `flow.rs`
  = `main.rs` names it on line 2. `flow.rs` names it on line 2.
  see src/main.rs:2-2 `main.rs` uses it
  see tests/flow.rs:2-2 `flow.rs` uses it

## `Response` [g-core-Response] 1.5 min
A struct, used by three other files.
`Response` is a struct in `model.rs` {1}.
Three other files use it, most of all `handler.rs` and `router.rs`.
{1} src/model.rs:26-29 struct
read src/model.rs:26-29 the definition
read src/handler.rs:9-9 used in `handler.rs`
read src/handler.rs:17-17 used in `handler.rs`
? Click a file that uses `Response`.
  src/handler.rs
  src/router.rs
  src/app.rs
  hint: Look in the Service layer.
  = Three files would have been right: `handler.rs`, `router.rs` and `app.rs`.
  see src/handler.rs:6-6 `handler.rs` uses it
  see src/router.rs:7-7 `router.rs` uses it

## `NoteService` [g-core-NoteService] 1.5 min
Generic over the storage backend.
`NoteService` is a struct in `service.rs` {1}. It has three methods: `with_store`, `create` and `fetch`.
Three other files use it, most of all `handler.rs` and `router.rs`.
{1} src/service.rs:6-8 struct
read src/service.rs:6-8 the definition
read src/app.rs:3-3 used in `app.rs`
read src/handler.rs:3-3 used in `handler.rs`
idea: Trait bounds, line 6
? Which of these files use `NoteService`? Choose all that do.
  [x] `app.rs`
  [ ] `validate.rs`
  [ ] `main.rs`
  [x] `handler.rs`
  = `app.rs` names it on line 3. `handler.rs` names it on line 3.
  see src/app.rs:3-3 `app.rs` uses it
  see src/handler.rs:3-3 `handler.rs` uses it

## `MemoryStore` [g-core-MemoryStore] 1.5 min
A struct with three methods, used by one other file.
`MemoryStore` is a struct in `store.rs` {1}. It has three methods: `empty`, `save` and `load`.
One other file uses it: `app.rs`.
{1} src/store.rs:14-17 struct
read src/store.rs:14-17 the definition
read src/app.rs:4-4 used in `app.rs`
? Click the file that uses `MemoryStore`.
  src/app.rs
  hint: Look in the Service layer.
  = Only `app.rs` does.
  see src/app.rs:4-4 `app.rs` uses it

## `handle_request` [g-core-handle_request] 1.5 min
Builds the service and handles one request, turning errors into a 400 response.
`handle_request` is a function in `app.rs` {1}.
Two other files use it, most of all `flow.rs` and `main.rs`.
{1} src/app.rs:7-16 function
read src/app.rs:7-16 the definition
read src/main.rs:1-1 used in `main.rs`
read tests/flow.rs:1-1 used in `flow.rs`
? Which of these files use `handle_request`? Choose all that do.
  [ ] `service.rs`
  [ ] `model.rs`
  [x] `main.rs`
  [x] `flow.rs`
  = `main.rs` names it on line 1. `flow.rs` names it on line 1.
  see src/main.rs:1-1 `main.rs` uses it
  see tests/flow.rs:1-1 `flow.rs` uses it

# Inside validate
Read the files of `validate` in an order that makes sense: what others lean on comes first.
Say what the main files of `validate` are for

## `lib.rs` [g-validate-src-lib-rs] 1.5 min
A tiny notes service used as a fixture.
`lib.rs` has 11 lines {1}.
One other file uses it, namely `validate.rs`.
{1} src/lib.rs:1-11 the whole file
read src/lib.rs:1-11 the whole file
? Click the file that uses `lib.rs`.
  src/validate.rs
  hint: Look in the Validate layer.
  = Only `validate.rs` does.
  see src/validate.rs:19-19 `validate.rs` uses it

## `validate.rs` [g-validate-src-validate-rs] 1.5 min
Three named things in 25 lines.
`validate.rs` has 25 lines. The part that others use most is `check_title` {1}.
Two other files use it, first of all `store.rs`. It leans on two files itself.
{1} src/validate.rs:6-15 function
read src/validate.rs:6-15 function
? Click a file that uses `validate.rs`.
  src/store.rs
  tests/flow.rs
  hint: Look in the Store layer.
  = Two files would have been right: `store.rs` and `flow.rs`.
  see src/store.rs:5-5 `store.rs` uses it
  see tests/flow.rs:3-3 `flow.rs` uses it

# Inside service
Read the files of `service` in an order that makes sense: what others lean on comes first.
Say what the main files of `service` are for

## `model.rs` [g-service-src-model-rs] 1.5 min
Four named things in 29 lines.
`model.rs` has 29 lines. The parts that others use most are `Note` {1}, `Request` {2} and `Response` {3}.
Seven other files use it, first of all `store.rs`.
{1} src/model.rs:2-6 struct
{2} src/model.rs:9-13 struct
{3} src/model.rs:26-29 struct
read src/model.rs:2-6 struct
read src/model.rs:9-13 struct
read src/model.rs:26-29 struct
? Click a file that uses `model.rs`.
  src/main.rs
  src/handler.rs
  src/router.rs
  src/service.rs
  src/store.rs
  src/app.rs
  tests/flow.rs
  hint: Look in the Service or the Store layer.
  = Seven files would have been right, among them `main.rs`, `handler.rs` and `router.rs`.
  see src/main.rs:2-2 `main.rs` uses it
  see src/handler.rs:6-6 `handler.rs` uses it

## `service.rs` [g-service-src-service-rs] 1.5 min
Five named things in 22 lines.
`service.rs` has 22 lines. The part that others use most is `NoteService` {1}.
Three other files use it, first of all `handler.rs`. It leans on three files itself.
{1} src/service.rs:6-8 struct
read src/service.rs:6-8 struct
? Click a file that uses `service.rs`.
  src/app.rs
  src/handler.rs
  src/router.rs
  hint: Look in the Service layer.
  = Three files would have been right: `app.rs`, `handler.rs` and `router.rs`.
  see src/app.rs:3-3 `app.rs` uses it
  see src/handler.rs:3-3 `handler.rs` uses it

## `handler.rs` [g-service-src-handler-rs] 1.5 min
Two named things in 23 lines.
`handler.rs` has 23 lines. The parts that others use most are `create_note` {1} and `show_note` {2}.
One other file uses it, namely `router.rs`. It leans on four files itself.
{1} src/handler.rs:6-15 function
{2} src/handler.rs:17-23 function
read src/handler.rs:6-15 function
read src/handler.rs:17-23 function
? What does `handler.rs` lean on? Choose all that apply.
  [x] `error.rs`
  [ ] `main.rs`
  [ ] `router.rs`
  [x] `model.rs`
  hint: The imports at the top of a file tell you most of it.
  = It uses `error.rs` on line 6. It uses `model.rs` on line 6.
  see src/handler.rs:6-6 uses `error.rs`
  see src/handler.rs:6-6 uses `model.rs`

## `router.rs` [g-service-src-router-rs] 1.5 min
One named thing in 19 lines.
`router.rs` has 19 lines. The part that others use most is `dispatch` {1}.
One other file uses it, namely `app.rs`. It leans on five files itself.
{1} src/router.rs:7-19 function
read src/router.rs:7-19 function
? Which of these calls `dispatch`?
  [ ] `main`
  [ ] `Request::build`
  [ ] `NoteService::with_store`
  [x] `handle_request`
  = `handle_request` calls it on line 9 of `app.rs`.
  see src/app.rs:9-9 `handle_request` calls it (0.85)

## `app.rs` [g-service-src-app-rs] 1.5 min
One named thing in 16 lines.
`app.rs` has 16 lines. The part that others use most is `handle_request` {1}.
Two other files use it, first of all `flow.rs`. It leans on four files itself.
{1} src/app.rs:7-16 function
read src/app.rs:7-16 function
? Which of these files uses something from `app.rs`?
  [ ] `model.rs`
  [ ] `handler.rs`
  [x] `main.rs`
  [ ] `router.rs`
  = `main.rs` does, for the first time on line 1.
  see src/main.rs:1-1 `main.rs` uses it

## `main.rs` [g-service-src-main-rs] 1.5 min
One named thing in eight lines.
`main.rs` has eight lines. It defines `main` {1}.
No other file uses it. It leans on two files itself.
{1} src/main.rs:4-8 function
read src/main.rs:4-8 function
? What does `main.rs` lean on? Choose all that apply.
  [ ] `service.rs`
  [x] `model.rs`
  [ ] `handler.rs`
  [x] `app.rs`
  hint: The imports at the top of a file tell you most of it.
  = It uses `app.rs` on line 1. It uses `model.rs` on line 2.
  see src/main.rs:1-1 uses `app.rs`
  see src/main.rs:2-2 uses `model.rs`

# Inside tests
Read the files of `tests` in an order that makes sense: what others lean on comes first.
Say what the main files of `tests` are for

## `Cargo.toml` [g-tests-Cargo-toml] 1 min
One named thing in 15 lines.
`Cargo.toml` has 15 lines {1}.
No other file uses it.
{1} Cargo.toml:1-15 the whole file
read Cargo.toml:1-15 the whole file

## `flow.rs` [g-tests-tests-flow-rs] 1.5 min
Five named things in 35 lines.
`flow.rs` has 35 lines {1}.
No other file uses it. It leans on three files itself.
{1} tests/flow.rs:1-35 the whole file
read tests/flow.rs:1-35 the whole file
? What does `flow.rs` lean on? Choose all that apply.
  [ ] `service.rs`
  [x] `model.rs`
  [ ] `handler.rs`
  [x] `app.rs`
  hint: The imports at the top of a file tell you most of it.
  = It uses `app.rs` on line 1. It uses `model.rs` on line 2.
  see tests/flow.rs:1-1 uses `app.rs`
  see tests/flow.rs:2-2 uses `model.rs`
