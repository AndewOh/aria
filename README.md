# Aria

> AI 시대를 겨냥한 만능 시스템 언어.
> C/C++/Rust의 저수준 능력 + GC 언어의 ergonomics + 효과 시스템 + 1급 명세를 한 언어에.

**현재 상태**: 0.1 prototype 동작 중 — `aria run examples/runnable/01_hello.aria` 실행 가능. 118 테스트 통과.

```bash
$ cd aria && cargo build --release
$ ./target/release/aria run ../examples/runnable/02_arith.aria
add(3, 4) =
7
5! =
120
```

## 핵심 한 줄

```
Aria = (Python ergonomics) + (Rust safety) + (C control)
     + (Effect system) + (1급 명세) + (AI-first tooling)
```

## 왜 새 언어인가

기존 언어는 **사람의 인지 제약** 위에 설계되었습니다. AI가 코드를 짜는 시대엔 제약이 다릅니다:

- AI는 큰 컨텍스트를 다루지만, **지역적으로 검증 불가능한 코드에서 환각**을 일으킴
- AI는 **시그니처에 박힌 정보**를 가장 잘 활용함 (효과·계약·타입)
- AI는 **"한 가지 일을 하는 한 가지 방식"**일 때 정확도가 급증함
- 그러나 AI도 사람도 **저수준 제어가 필요한 순간이 있음** — Rust처럼 어렵지 않게

Aria는 이 모든 걸 **한 언어 안에서 모드별로 선택 가능**하게 합니다.

## 한눈에 보는 차별점

| | C | C++ | Rust | Go | Python | **Aria** |
|---|---|---|---|---|---|---|
| GC (선택) | ✗ | ✗ | ✗ | ✓ | ✓ | **✓ 모드별** |
| 수동 메모리 | ✓ | ✓ | ✓ | ✗ | ✗ | **✓ 4가지 모드** |
| 메모리 안전 기본 | ✗ | ✗ | ✓ | ✓ | ✓ | **✓** |
| Effect 추적 | ✗ | ✗ | 부분 | 부분 | ✗ | **✓ 1급** |
| 1급 명세 | ✗ | ✗ | ✗ | ✗ | ✗ | **✓** |
| Bare-metal | ✓ | ✓ | ✓ | ✗ | ✗ | **✓** |
| WASM | 부분 | 부분 | ✓ | 부분 | 부분 | **✓** |
| AI 친화도 | 낮음 | 낮음 | 중 | 높음 | 높음 | **최고 목표** |

## 4가지 메모리 모드 — 한 프로젝트 안에 공존

```aria
@gc       fn web_handler(...)        // Python 수준 ergonomics
@own      fn parse_packet(...)       // Rust ownership
@arena    fn render_frame(...)       // 일괄 해제, 게임/요청 스코프
@embedded fn isr_uart()              // bare-metal, alloc 금지
```

영역 간 데이터 이동은 컴파일러가 안전하게 강제합니다.

## 효과는 항상 시그니처에

```aria
fn parse(s: &str) -> Result[Int, ParseErr]            // 순수
fn read_file(p: Path) -> Result[String, IoErr] !{io}  // I/O 효과 명시
fn save(u: User) -> Result[(), DbErr] !{io, Db}       // 사용자 효과
```

AI는 시그니처만 보고 "이 함수가 무엇을 건드리는지" 정확히 압니다.

## 명세는 1급 시민

```aria
fn binary_search(xs: &SortedVec[Int], target: Int) -> Option[Index]
  ensures r => match r {
    Some(i) => xs[i] == target,
    None    => not_in(xs, target)
  }
{ ... }
```

SMT solver가 가능한 범위까지 정적 검증, 나머지는 런타임 contract.

## 문서

- [SPEC.md](./SPEC.md) — 언어 명세 (draft v0.0.1)
- [COMPETITIVE_ANALYSIS.md](./COMPETITIVE_ANALYSIS.md) — 경쟁 언어(Mojo·Roc·Zig·Unison·Gleam·Carbon) 분석
- [DOMAIN_DECISION.md](./DOMAIN_DECISION.md) — 1.0 첫 도메인 = **백엔드** 결정 근거
- [examples/](./examples/) — 8개 예제 (hello → embedded → FFI까지)

## 1.0 첫 도메인 = 백엔드

만능성은 1.x로 분리합니다. 1.0은 백엔드(서비스/API)에서 *완결*하는 것이 목표.

이유 ([DOMAIN_DECISION.md](./DOMAIN_DECISION.md) 상세):
- AI 친화성 격차가 가장 큰 영역 (Python·Node 동적 타입 환각 + Go 효과/명세 부재)
- 4모드 공존 베팅의 가장 안전한 검증 무대 (`@gc` 위주)
- 학습 데이터 부트스트랩에 가장 유리 (TS/Node 백엔드 코드 풍부)
- 채택 신호가 가장 빠름

## 로드맵 (Phase C/D 후 재정렬)

| Phase | 목표 |
|---|---|
| 0.1 | **수직 슬라이스 인터프리터** — `01_hello.aria` + 단순 산술 실행 |
| 0.2 | minimal LSP + fmt + pkg |
| 0.3 | Effect system 추론, Result/Option, std minimal |
| 0.4 | LLVM 백엔드, `@own` 모드 |
| 0.5 | `@gc` 모드 추가 — **2모드 공존 시연** |
| 0.6 | `@arena`, `@embedded` — **4모드 공존 시연** (실패 시 SPEC §1 재설계) |
| 0.7 | 명세 *런타임 contract*, semantic query RPC, TS subset 트랜스파일러 alpha |
| 0.8 | async runtime, 백엔드 std 완성 (HTTP/JSON/DB/log/...) |
| **1.0** | **백엔드 도메인 완결** ([DOMAIN_DECISION.md](./DOMAIN_DECISION.md)) |
| 1.x | WASM·embedded, 정적 명세 검증, 자체 호스팅 |

## 가장 큰 리스크

**학습 데이터 부재**. 새 언어는 AI가 자연스럽게 잘 쓸 수 없습니다.
대응:
1. TypeScript subset 트랜스파일러 동시 출시
2. 50K LOC 시드 코퍼스 자체 작성, fine-tune 데이터로 공개
3. 시맨틱 쿼리 RPC를 첫날부터 — 모르는 API는 환각 대신 조회
