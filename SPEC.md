# Aria — Language Specification (v0.0.1 draft)

> 가설: "C/C++/Rust보다 만능"이려면 *저수준 제어*와 *고수준 ergonomics*가 같은 언어 안에서 **선택 가능**해야 한다. 그 선택은 항상 *시그니처에 명시*되어야 하며, 타입 검사기가 영역 간 경계를 강제한다.

---

## 0. 한 줄 요약

```
Aria = (Python ergonomics) + (Rust safety) + (C control) + (Effect system) + (1급 명세) + (AI-first tooling)
```

기존 언어 대비 포지셔닝:

| 속성 | C | C++ | Rust | Go | Python | **Aria** |
|---|---|---|---|---|---|---|
| GC (선택적) | ✗ | ✗ | ✗ | ✓ | ✓ | **✓ (모드별)** |
| 수동 메모리 | ✓ | ✓ | ✓ (ownership) | ✗ | ✗ | **✓ (4가지 모드)** |
| 메모리 안전 (기본) | ✗ | ✗ | ✓ | ✓ | ✓ | **✓** |
| Effect 추적 | ✗ | ✗ | 부분 | 부분 | ✗ | **✓ (1급)** |
| 명세/계약 (1급) | ✗ | ✗ | ✗ | ✗ | ✗ | **✓** |
| Bare-metal | ✓ | ✓ | ✓ | ✗ | ✗ | **✓** |
| WASM | 부분 | 부분 | ✓ | 부분 | 부분 | **✓** |
| 컴파일 속도 | ⚡ | 🐢 | 🐢🐢 | ⚡ | n/a | **⚡ 목표** |
| AI 코드 생성 친화 | 낮음 | 낮음 | 중 | 높음 | 높음 | **최고 목표** |

---

## 1. 핵심 설계 베팅

1. **메모리 모드는 코드 영역마다 선택 가능**. GC가 필요한 곳엔 GC, 없어야 할 곳엔 없게. 한 프로그램 안에서 공존.
   > ⚠ **이 디자인은 *전례 없음*** — 분석한 6개 신생 언어 중 누구도 4모드 안전 공존을 입증 안 함 (가장 가까운 Mojo도 2모드, 그조차 가장 어려운 부분). **0.5 단계 prototype 시연 전까지는 *가설*로 취급**. 시연 실패 시 SPEC 전체 재설계. 자세한 내용은 [COMPETITIVE_ANALYSIS.md §6.7](./COMPETITIVE_ANALYSIS.md).
2. **효과는 *추론*되고, *모듈 외부 노출 시그니처에서는 강제*된다**. 함수 본문에서 매번 `!{io, alloc}` 작성 안 해도 됨 — 컴파일러가 추론. 단, public 시그니처는 명시 필수. (Koka의 row-polymorphic effects를 참고하되, 추론 에러 메시지에 별도 투자 필요.)
3. **명세(`requires`/`ensures`)는 1급**. **0.x ~ 1.0**: 런타임 contract만. **1.x**: SMT solver 정적 검증 추가. (정적 검증을 1.0 전 필수로 두면 1.0이 안 옴 — Roc/Mojo/Unison 함정 회피.)
4. **One Obvious Way**. 함수 정의·반복·에러 처리·동시성 — 각각 한 가지 방식.
5. **언어 + 도구 = 한 바이너리**. `aria` 하나에 컴파일러·LSP·포맷터·패키지·테스트·문서. AI 에이전트는 시맨틱 쿼리 RPC로 조회. **기존 워크플로(git/diff/PR/IDE)는 깨지 않음** — Unison 함정 회피.
6. **기존 생태계와의 무손실 FFI**. C ABI 1급, Python·JS/TS 바인딩 자동 생성. **점진 마이그레이션 경로**: TS 파일 1개를 Aria 파일 1개로 바꿔도 동작 (Carbon 모델).

---

## 2. 메모리 모델 (만능성의 핵심)

함수/모듈/블록 단위로 **메모리 모드**를 선언. 각 모드의 보장과 제약이 다름.

### 2.1 네 가지 모드

| 모드 | 키워드 | 할당자 | 안전 | 사용처 |
|---|---|---|---|---|
| **GC** (default) | `@gc` | 트레이싱 GC | 메모리 안전 | 일반 앱·웹 백엔드 |
| **Owned** | `@own` | 스택/`Box`, RAII | 메모리 안전 | 시스템·고성능 |
| **Arena** | `@arena(name)` | 영역 단위 일괄 해제 | 메모리 안전 | 요청-스코프, 게임 프레임 |
| **Raw** | `@raw` | 수동 (`alloc`/`free`) | `unsafe` 필요 | 임베디드, 커널, FFI |

기본은 `@gc`. 모듈/함수 헤더에 `@own`, `@arena`, `@raw`를 적으면 그 영역은 해당 규칙을 따름. 컴파일러가 영역 경계에서 변환을 강제.

### 2.2 영역 간 데이터 이동

```aria
@gc fn high_level(s: String) -> Int { s.len() }

@own fn low_level(s: &str) -> Int !{} {
  s.len()
}

@gc fn bridge() {
  let s: String = "hello"          // GC heap
  let n = low_level(&s.as_str())   // borrow into @own context — 안전
  print(n)
}
```

규칙:
- `@own` → `@gc`: 자유 (값 복사 또는 borrow)
- `@gc` → `@own`: borrow만 가능 (수명 추론). 소유권 이전은 명시적 `into_owned()`
- `@raw` 진입은 항상 `unsafe { ... }` 블록 안에서

### 2.3 `no_std` / 임베디드

```aria
@embedded module driver {
  // GC 금지, alloc 금지(opt-in), panic은 abort, std 일부만
  ...
}
```

`@embedded`는 `@own`의 강한 변종. 동적 할당이 기본 금지(명시적 opt-in 시 허용). bare-metal과 WASM 작은 바이너리 타깃 모두 사용.

---

## 3. 효과 시스템

함수 시그니처의 `!{...}`가 효과 집합. 비어있으면 순수 함수.

### 3.1 표준 효과

| 효과 | 의미 |
|---|---|
| `io` | OS I/O (파일·네트워크·콘솔) |
| `mut` | 참조된 값의 가변 변경 |
| `alloc` | 힙 할당 |
| `panic` | 패닉 가능 |
| `async` | 비동기 실행 (.await 가능) |
| `time` | 현재 시간 의존 |
| `random` | 난수 의존 |
| `unsafe` | 안전 보장 약화 |

사용자 정의 효과도 가능 (`effect Db`, `effect Log`).

### 3.2 예시

```aria
fn parse(s: &str) -> Result[Int, ParseErr]            // 순수
fn read_file(p: Path) -> Result[String, IoErr] !{io}  // I/O 효과
fn save(u: User) -> Result[(), DbErr] !{io, Db}       // I/O + 사용자 효과

// 효과 누설은 컴파일 에러:
fn pure_calc(x: Int) -> Int {
  print(x)        // ✗ ERROR: 'io' effect not declared
  x * 2
}
```

### 3.3 효과 다형성

```aria
fn map[T, U, e](xs: [T], f: fn(T) -> U !{e}) -> [U] !{e}
```

`e`는 효과 변수. `map`은 `f`가 가진 효과를 그대로 합친다.

---

## 4. 타입 시스템

- **추론**: Hindley-Milner 변형. *모듈 외부 노출 시그니처는 명시 필수*.
- **구조**: 대수적 타입 (sum + product). 클래스/상속 없음. 트레이트 + 컴포지션.
- **제네릭**: 트레이트 바운드. 모노모르피제이션 (Rust 모델).
- **선형/affine 타입**: `@own` 모드에서 `Box[T]`는 affine. drop이 명시적이거나 자동.
- **Refinement**: 가벼운 형태. `type Index = Int where it >= 0`. SMT가 풀 수 있는 범위만.
- **No null**. 모든 nullable은 `Option[T]`.
- **No exception**. 모든 실패는 `Result[T, E]`. `?` 연산자로 전파.

### 4.1 ADT

```aria
type Shape =
  | Circle { r: Float }
  | Rect   { w: Float, h: Float }
  | Tri    { a: Float, b: Float, c: Float }

fn area(s: Shape) -> Float =
  match s {
    Circle { r }       => 3.14159 * r * r
    Rect   { w, h }    => w * h
    Tri    { a, b, c } => heron(a, b, c)
  }
```

### 4.2 트레이트

```aria
trait Display {
  fn show(self) -> String
}

impl Display for Shape {
  fn show(self) -> String =
    match self {
      Circle { r } => "Circle(r=" ++ r.show() ++ ")"
      ...
    }
}
```

상속 없음. 디폴트 메서드는 트레이트 안에서 가능.

---

## 5. 명세(Specification) 1급

함수 위에 `requires`/`ensures`/`invariant`를 직접 붙임. 컴파일러는 가능한 만큼 SMT로 정적 검증, 나머지는 런타임 contract로 폴백 (또는 `#[strict]`로 정적만 허용).

```aria
fn binary_search(xs: &[Int], target: Int) -> Option[Index]
  requires sorted(xs)
  ensures  r => match r {
    Some(i) => xs[i] == target,
    None    => not_in(xs, target)
  }
{
  ...
}
```

AI 워크플로:
1. AI가 `requires`/`ensures` 작성 → 사람 검토
2. AI가 본문 작성 → 컴파일러가 명세 일치 검증
3. 위반 시 머신리더블 에러로 다음 시도

**이게 AI 코드 생성에 주는 가장 큰 무기.** 의도-구현 mismatch가 컴파일 타임에 잡힘.

---

## 6. 동시성

**구조적 동시성** + **메시지 패싱** + **데이터 레이스 정적 금지**.

```aria
async fn fetch_all(urls: [Url]) -> [Result[Body, IoErr]] !{io, async} {
  scope { s =>                       // 구조적 스코프
    urls.map(|u| s.spawn(fetch(u)))  // 자식 태스크
        .collect()                   // 모두 끝날 때까지 대기 (보장)
  }
}
```

- 스코프 끝나면 모든 자식 태스크 종료 보장
- 채널은 표준 라이브러리 (`Chan[T]`)
- `Send`/`Sync`는 자동 도출 (Rust 모델)
- Actor는 표준 라이브러리 (언어 키워드 아님)

---

## 7. 에러 처리

```aria
fn load_user(id: UserId) -> Result[User, LoadErr] !{io, Db} {
  let row = db.query("...", id)?    // ? 가 LoadErr로 변환
  parse_user(row)?
}
```

- 모든 fallible은 `Result`
- `?`로 전파, `match`로 분기
- `panic`은 *복구 불가능한* 버그 신호 — 효과로 추적됨

---

## 8. 컴파일 타깃

`aria build --target <T>`로 선택:

- `native` — LLVM IR → 네이티브 (기본)
- `wasm` — WebAssembly (WASI, web)
- `embedded` — bare-metal (`@embedded` 코드만)
- `c` — C 소스로 transpile (임베디드 toolchain 호환)
- (계획) `bytecode-vm` — 빠른 iteration, AI dev loop용

---

## 9. 도구 통합 (AI-first)

`aria` 한 바이너리:
- `aria build / run / fmt / test / doc`
- `aria lsp` — LSP 서버
- `aria query` — **시맨틱 쿼리 RPC** (AI 에이전트용)
  - `effects_of <fn>` — 함수의 효과 집합
  - `callers_of <fn>` — 호출자 위치
  - `impls_of <trait>` — 트레이트 구현체
  - `type_at <file:line:col>` — 위치의 타입
  - `find_by_signature "fn(&str) -> Int"` — 시그니처 검색
- `aria pkg` — 패키지 매니저 (lockfile 결정론적, content-addressed)

**컴파일러 에러는 사람용 메시지 + JSON 머신 출력 둘 다 항상 생성.** AI는 JSON 모드 사용, 다음 시도에 충분한 컨텍스트 자동 동봉.

---

## 10. 문법 개요 (TypeScript-ish 베이스, AI 친화)

이유: AI는 TS/Python에 가장 강함. 익숙한 문법 위에 새 의미를 얹어 학습 데이터 부재 문제를 완화.

**Statement separator는 `;`** (newline 아님). Rust/C와 동일. Python 모델은 명시적으로 *피함* — 줄 단위 의미가 AI 생성 시 trailing-whitespace 환각을 유발한 사례가 많음. block-like 식(`if`/`match`/`loop`/`while`/`for`/`scope`/`unsafe`/`{...}`)이 statement 위치에 단독으로 있을 때만 `;` 생략 가능 (Rust 모델).

```aria
// 1) 함수 정의는 한 가지: fn
fn add(a: Int, b: Int) -> Int = a + b

// 2) 람다도 fn
let inc = fn(x: Int) -> Int = x + 1

// 3) let은 불변 기본, mut은 명시
let x = 1;
let mut y = 2;
y = 3;

// 4) 모듈 / import
import std.{io, fs};
import http from "https://aria-pkg.dev/http@1.0";

// 5) 한 가지 반복
for u in users { print(u.name) }
xs.map(|x| x * 2).filter(|x| x > 0).sum()

// 6) 불변 + 가변 컬렉션 분리
let xs: [Int] = [1, 2, 3];              // immutable
let mut ys: Vec[Int] = Vec.new();       // growable
ys.push(1);
```

---

## 11. C/C++/Rust 대비 우위 — 같은 작업 비교

### 11.1 작업: HTTP 핸들러 + DB 쓰기

**Rust** (대략 35줄 + 라이프타임 고민):
```rust
async fn handler(State(db): State<Pool>, Json(req): Json<Req>)
  -> Result<Json<Resp>, AppError> {
    let user = sqlx::query_as!(User, "SELECT ...").fetch_one(&db).await?;
    ...
}
```

**Aria**:
```aria
@gc
async fn handler(db: &Db, req: CreateReq) -> Result[Resp, AppErr] !{io, Db, async}
  requires req.email.is_valid()
{
  let user = db.query_one(User, "SELECT ...", req.email).await?
  Ok(Resp { id: user.id })
}
```

- 라이프타임 명시 불필요 (GC 모드)
- 효과가 시그니처에 — AI는 이걸 보고 "트랜잭션 안에서 호출 가능한가" 즉시 판단
- `requires`로 사전조건 명시 — fuzz/test 자동 생성에 활용

### 11.2 작업: 임베디드 인터럽트 핸들러

**Aria**:
```aria
@embedded
fn isr_uart() !{unsafe} {
  unsafe {
    let byte: U8 = read_volatile(UART_DATA)
    RX_BUFFER.push(byte)
  }
}
```

C와 같은 코드 무게에 메모리 안전 (버퍼는 정적 크기 검증), 효과 추적 보너스.

### 11.3 작업: 게임 프레임 업데이트 (arena)

```aria
@arena(frame)
fn update(world: &mut World, dt: Float) !{mut, alloc} {
  let particles: Vec[Particle] = world.particles.alive()
  let new_particles: Vec[Particle] = spawn_burst(world.events)
  // frame arena는 프레임 끝에 일괄 해제 — GC 압박 없음, free() 호출 없음
  world.draw(particles ++ new_particles)
}
```

C/C++의 arena 패턴을 *언어가 안전하게 보장*. Rust로도 가능하지만 ergonomics가 험함.

---

## 12. 안 하는 것 (Non-goals)

- **클래스 상속** — 컴포지션 + 트레이트로 충분
- **연산자 오버로딩 자유화** — 정해진 트레이트(`Add`, `Sub`, ...)만
- **암묵적 형변환** — 모두 명시적 (`as`)
- **매크로의 자유로운 메타프로그래밍** — 위생적 매크로 + 컴파일러 플러그인은 별도 빌드 단계
- **여러 가지 함수 정의 문법** — `fn` 하나
- **여러 패키지 매니저** — `aria pkg` 하나

---

## 13. 학습 데이터 부재 문제 — 부트스트랩 전략

(현실적 직시)

1. **TypeScript subset 트랜스파일러**부터: Aria 코드 → TS로 변환되는 *엄격 모드 TS*를 같이 출시. 초기 사용자는 TS로 익숙하게 시작, 점진적으로 Aria 기능 추가.
2. **합성 코퍼스**: 표준 라이브러리 + 50K LOC의 시드 예제를 자체 작성. AI fine-tune 데이터로 공개.
3. **AI 도구 의존 보강**: 시맨틱 쿼리 RPC를 첫날부터 노출. 모르는 API는 환각 대신 조회.
4. **에러 메시지 → 학습 시그널**: 실패한 컴파일과 성공한 수정 페어를 (옵트인) 수집해 보조 데이터셋.

---

## 14. 로드맵 (개략, Phase C 분석 후 재정렬)

| Phase | 목표 |
|---|---|
| 0.1 | **수직 슬라이스 인터프리터**: 파서 + 타입 검사기 (effect/spec parse-only) + 트리워킹 평가. `01_hello.aria`와 단순 산술 실행. |
| 0.2 | minimal LSP + fmt + pkg (도구 우선 전략 — Gleam·Mojo 교훈) |
| 0.3 | Effect system 추론 + 시그니처 강제, Result/Option, 표준 라이브러리 minimal |
| 0.4 | LLVM 백엔드, `@own` 모드 — *단일 모드*로 native 타깃 입증 |
| 0.5 | `@gc` 모드 추가 — **2모드 공존 시연**. Mojo 수준 도달이 베팅 1차 검증. |
| 0.6 | `@arena`, `@embedded` — **4모드 공존 시연**. 실패 시 SPEC §1 베팅 재설계. |
| 0.7 | 명세 *런타임 contract*, semantic query RPC, TS subset 트랜스파일러 alpha |
| 0.8 | WASM 타깃, async runtime, 1.0 도메인 (Phase D 결정) 표준 라이브러리 완성 |
| **1.0** | **단일 도메인 완결.** 만능성은 1.x로 분리. |
| 1.x | 명세 정적 검증 (Z3), 자체 호스팅, 추가 도메인 표준 라이브러리 |

---

## 15. 열린 질문 (의도적 미결)

1. **GC 알고리즘 + 다중 모드 공존의 미해결 문제** ([COMPETITIVE_ANALYSIS.md §6.7](./COMPETITIVE_ANALYSIS.md) 참조):
   - moving GC + `@own` borrow 시 포인터 무효화 — moving 금지 또는 pinning
   - `@arena` → `@gc` 참조 시 root 등록 메커니즘
   - 모드별 `Vec<T>` 표현 분리 → 단형화 폭발 우려
2. **Refinement 깊이**: 어디까지 SMT로 풀고 어디부터 contract? — 1.x 결정.
3. **`@own` 라이프타임 추론**: Rust보다 단순화 가능? (대부분 비대여형 ownership만 노출하고 borrow는 inference로 숨기기)
4. **매크로/메타프로그래밍**: 1.0에 넣을지, 한참 뒤로 미룰지 — 현재 미루는 쪽
5. **타깃 플랫폼 우선순위**: → **Phase D에서 결정** ([DOMAIN_DECISION.md](./DOMAIN_DECISION.md))
6. **TS subset 트랜스파일러를 Aria 1.0보다 *먼저* 출시할지** — Mojo의 Python 호환 부트스트랩 모방. 0.7에 alpha.

(이건 prototype 만들면서 결정)
