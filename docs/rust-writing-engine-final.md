# Rust 필기 엔진 최종 구성 문서

## 문서 버전

```text
Version: 1.0 Final
Policy: Frontend Independent Rust Writing Engine
Palm Rejection: Writing Mode Touch Input Full Block
Legal Policy: Commercial-safe dependency and resource usage
```

---

## 1. 문서 목적

이 문서는 Flutter 기반 필기앱에서 사용할 Rust 필기 엔진의 구조를 정의한다.

이 문서의 목표는 단순히 선을 그리는 기능을 만드는 것이 아니다. 사용자가 실제 필기앱에서 원하는 기능을 엔진 요구사항으로 바꾸고, 프론트엔드가 바뀌어도 유지 가능한 독립 필기 엔진을 설계하는 것이다.

Rust 필기 엔진은 UI를 담당하지 않는다. 엔진은 입력 처리, 스트로크 생성, 필기 보정, 지우개, 선택 도구, PDF 주석 데이터, 검색 가능한 필기 데이터, 저장 데이터, 렌더링 데이터를 담당한다.

Flutter는 화면 UI, 버튼, 툴바, PDF 표시, 페이지 이동, 파일 선택, Canvas 표시를 담당한다.

---

## 2. 최종 목표

Rust 필기 엔진은 특정 프론트엔드에 묶이지 않는다.

```text
Flutter 변경 가능
React Native 변경 가능
Windows Native UI 변경 가능
WebAssembly 기반 Web UI 변경 가능
```

프론트엔드가 바뀌어도 Rust 엔진의 핵심 로직은 유지되어야 한다.

이를 위해 Rust 엔진은 다음 원칙을 따른다.

```text
UI 프레임워크에 직접 의존하지 않는다
Flutter 전용 타입을 엔진 내부에 저장하지 않는다
Dart 타입을 Rust 핵심 모델에 직접 연결하지 않는다
화면 좌표와 페이지 좌표를 분리한다
렌더링 자체보다 렌더링 데이터를 반환한다
프론트별 연결 코드는 Adapter 계층으로 분리한다
저장 데이터는 플랫폼 독립 형식으로 관리한다
법적 문제가 생길 수 있는 외부 리소스와 라이브러리를 제한한다
```

---

## 3. 웹 조사 기반 사용자 요구 요약

필기앱 사용자가 반복적으로 기대하는 기능은 다음 범주로 정리된다.

```text
종이에 쓰는 것 같은 자연스러운 필기감
입력 지연이 거의 없는 반응성
필기 모드 터치 전체 차단
필압 기반 두께 변화
펜 기울기 기반 표현
부드러운 스트로크 안정화
정확한 지우개
전체 지우개와 부분 지우개
올가미 선택과 편집
도형 자동 보정
PDF 위 필기와 주석
형광펜, 밑줄, 취소선, 메모, 도형 주석
손글씨 검색
손글씨 텍스트 변환
필기와 녹음 시간 동기화
페이지와 노트 정리
템플릿과 배경지
내보내기
오프라인 사용
기기 간 동기화
데이터 보호
접근성
```

이 요구사항은 엔진 기능으로 바꿔야 한다. UI에서만 처리하면 프론트가 바뀔 때 다시 만들어야 하므로, 핵심 로직은 Rust 엔진에 넣는다.

---

## 4. 전체 구조

```text
Frontend
Flutter, React Native, Windows UI, Web UI
  ↓
Frontend Adapter
Flutter Adapter, Web Adapter, Native Adapter
  ↓
Rust Writing Engine
  ↓
Stroke Storage
  ↓
Render Data Generator
  ↓
Frontend Renderer
Canvas, Skia, Web Canvas, Native Renderer
```

Rust 엔진은 공통 필기 로직을 담당하고, 프론트엔드별 Adapter만 교체한다.

---

## 5. 역할 분리

### 프론트엔드 담당 영역

```text
화면 UI
펜 툴바
색상 선택
두께 선택
PDF 또는 노트 페이지 표시
터치 입력 수집
스타일 설정 전달
Rust 엔진 호출
렌더링 결과 표시
파일 선택
페이지 이동
사용자 설정 화면
```

### Rust 필기 엔진 담당 영역

```text
스트로크 데이터 생성
스트로크 보간
펜 압력 처리
펜 기울기 처리
필기 모드 touch 입력 전체 차단
지우개 충돌 판정
올가미 선택
도형 보정
손글씨 검색용 메타데이터 관리
PDF 주석 데이터 관리
Undo, Redo 관리
페이지별 필기 데이터 관리
좌표 변환
저장용 JSON 생성
렌더링용 데이터 생성
프론트 독립 데이터 모델 유지
라이선스 정책 준수
```

---

## 6. 프론트 변경 대응 구조

프론트엔드가 바뀔 때 수정되는 부분은 Adapter 계층으로 제한한다.

```text
Flutter Adapter
  ↓
Rust Writing Engine

React Native Adapter
  ↓
Rust Writing Engine

Windows Native Adapter
  ↓
Rust Writing Engine

WebAssembly Adapter
  ↓
Rust Writing Engine
```

Rust Writing Engine 내부에는 특정 프론트엔드 이름, 위젯, 화면 클래스, Canvas 객체가 들어가면 안 된다.

엔진은 다음과 같은 표준 입력만 받는다.

```json
{
  "event_type": "PointerMove",
  "page_id": "page_1",
  "pointer_id": 1,
  "pointer_type": "pen",
  "x": 120.5,
  "y": 300.2,
  "pressure": 0.8,
  "tilt_x": 12.0,
  "tilt_y": -6.0,
  "azimuth": 0.0,
  "altitude": 1.2,
  "twist": 0.0,
  "timestamp": 123456,
  "scale": 1.5,
  "offset_x": 20.0,
  "offset_y": 40.0
}
```

엔진은 다음과 같은 표준 출력만 반환한다.

```json
{
  "page_id": "page_1",
  "render_items": [
    {
      "stroke_id": "stroke_1",
      "tool_type": "pen",
      "color": "#000000",
      "width": 4.0,
      "opacity": 1.0,
      "points": [
        { "x": 100.0, "y": 200.0 },
        { "x": 105.0, "y": 205.0 }
      ]
    }
  ]
}
```

이 구조를 유지하면 프론트엔드가 바뀌어도 입력 변환과 출력 표시 방식만 바꾸면 된다.

---

## 7. 엔진 핵심 모듈 구성

```text
writing_engine/
  Cargo.toml
  LICENSE
  THIRD_PARTY_NOTICES.md
  DEPENDENCY_LICENSES.md
  src/
    lib.rs
    engine/
      mod.rs
      writing_engine.rs
      page_engine.rs
      document_engine.rs
    input/
      mod.rs
      input_event.rs
      pointer_state.rs
      input_coalescer.rs
      touch_blocker.rs
      hover_state.rs
    stroke/
      mod.rs
      stroke.rs
      stroke_point.rs
      stroke_style.rs
      stroke_builder.rs
      stroke_smoothing.rs
      stroke_prediction.rs
      stroke_metrics.rs
    tool/
      mod.rs
      tool_type.rs
      pen_tool.rs
      pencil_tool.rs
      marker_tool.rs
      highlighter_tool.rs
      eraser_tool.rs
      lasso_tool.rs
      shape_tool.rs
      text_tool.rs
    eraser/
      mod.rs
      eraser_engine.rs
      hit_test.rs
      stroke_splitter.rs
    selection/
      mod.rs
      selection_engine.rs
      lasso_selection.rs
      selection_transform.rs
      handwriting_edit.rs
    shape/
      mod.rs
      shape_recognizer.rs
      shape_normalizer.rs
      shape_model.rs
    transform/
      mod.rs
      viewport.rs
      coordinate_mapper.rs
      page_transform.rs
    history/
      mod.rs
      command.rs
      undo_redo_manager.rs
      operation_log.rs
    storage/
      mod.rs
      document_data.rs
      page_data.rs
      serializer.rs
      deserializer.rs
      migration.rs
    render/
      mod.rs
      render_item.rs
      render_layer.rs
      render_packet.rs
      dirty_region.rs
      render_cache.rs
    pdf/
      mod.rs
      pdf_annotation.rs
      pdf_mapping.rs
      pdf_export_model.rs
    search/
      mod.rs
      handwriting_index.rs
      ocr_result.rs
      search_index.rs
    sync/
      mod.rs
      sync_operation.rs
      conflict_resolver.rs
    ffi/
      mod.rs
      flutter_bridge.rs
      wasm_bridge.rs
      native_bridge.rs
    legal/
      mod.rs
      license_policy.rs
      dependency_policy.rs
```

---

## 8. 사용자 요구별 엔진 구현 명세

### 8.1 자연스러운 필기감

사용자 기대는 종이에 쓰는 것처럼 즉각적이고 부드러운 입력이다.

엔진 구현 항목은 다음과 같다.

```text
입력 이벤트 즉시 수신
좌표 누락 방지
이벤트 병합
스트로크 미리보기
필기 예측
곡선 보간
속도 기반 보정
필압 기반 두께 변화
기울기 기반 선 표현
펜 끝 위치 정확도 유지
```

필요 모듈은 다음과 같다.

```text
input/input_coalescer.rs
stroke/stroke_builder.rs
stroke/stroke_smoothing.rs
stroke/stroke_prediction.rs
render/render_packet.rs
render/dirty_region.rs
```

초기 구현은 필기 예측보다 입력 지연 최소화와 보간을 우선한다.

---

### 8.2 저지연 입력

입력 지연이 크면 사용자는 필기앱을 답답하게 느낀다.

엔진 구현 항목은 다음과 같다.

```text
PointerDown 즉시 active_stroke 생성
PointerMove마다 preview stroke 반환
전체 페이지 렌더링 금지
변경된 stroke만 render packet에 포함
Dirty Region 기반 부분 갱신
렌더링 캐시 유지
JSON 저장은 입력 중 수행하지 않음
Undo 기록은 PointerUp 이후 등록
```

성능 목표는 다음과 같다.

```text
입력 이벤트 처리 목표: 1ms에서 3ms 이내
프론트 렌더링 전달 목표: 프레임당 변경 데이터만 전송
저장 작업: 비동기 큐에서 처리
```

---

### 8.3 팜 리젝션

사용자는 손바닥을 화면에 올린 상태로 자연스럽게 쓰고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
pointer_type 구분
pen 입력 우선 처리
touch 입력 필터링
동시 입력 상태 관리
펜 입력 중 큰 면적 touch 무시
펜 주변 touch 입력 무시
펜 입력 중 touch 이벤트 전체 차단
touch 입력은 필기 stroke로 변환하지 않음
touch 입력은 지우개, 선택, 도형 입력으로도 사용하지 않음
제스처 모드에서만 touch 입력 허용
```

주의할 점은 다음과 같다.

```text
이 프로젝트의 팜 리젝션 정책은 단순 차단 방식이다
펜 입력이 활성화된 동안 pointer_type이 touch인 이벤트는 전부 무시한다
손바닥과 손가락을 세밀하게 구분하지 않는다
필기 모드에서는 터치 제스처보다 펜 입력 안정성을 우선한다
확대, 이동, 페이지 넘김은 별도의 제스처 모드에서 처리한다
```

필요 데이터는 다음과 같다.

```text
pointer_id
pointer_type
pointer_type
active_pen_state
timestamp
tool_mode
is_gesture_mode
```

---

### 8.4 필압 처리

사용자는 힘을 세게 주면 선이 두꺼워지고 약하게 주면 얇아지는 자연스러운 필기를 원한다.

엔진 구현 항목은 다음과 같다.

```text
pressure 값 저장
pressure smoothing
pressure curve 적용
최소 두께와 최대 두께 제한
도구별 pressure 반응도 설정
필압 미지원 기기 fallback 처리
```

필압 적용 공식 예시는 다음과 같다.

```text
effective_width = base_width * pressure_curve(pressure)
```

필압을 지원하지 않는 기기에서는 다음 방식으로 대체한다.

```text
기본 pressure = 1.0
속도 기반 두께 변화 옵션 제공
도구별 고정 두께 사용
```

---

### 8.5 펜 기울기와 방향

사용자는 연필, 마커, 브러시처럼 기울기에 따라 다른 표현을 기대할 수 있다.

엔진 구현 항목은 다음과 같다.

```text
tilt_x 저장
tilt_y 저장
azimuth 저장
altitude 저장
twist 저장
도구별 기울기 반응 설정
브러시 폭 방향 계산
기울기 미지원 기기 fallback 처리
```

초기 버전에서는 기울기 값을 저장만 하고, 연필 도구와 마커 도구에서 순차적으로 적용한다.

---

### 8.6 Hover 미리보기

사용자는 펜을 화면에 닿기 전에 위치를 미리 보고 싶어 할 수 있다.

엔진 구현 항목은 다음과 같다.

```text
PointerHover 이벤트 수신
현재 도구 커서 반경 계산
지우개 크기 미리보기
펜 색상과 두께 미리보기
형광펜 영역 미리보기
```

Hover는 하드웨어 지원 여부에 따라 동작한다. 지원하지 않는 기기에서는 비활성화한다.

---

### 8.7 펜 도구

사용자는 일반 펜, 연필, 마커, 형광펜을 구분해서 쓰고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
Pen
Pencil
Marker
Highlighter
Brush
```

각 도구는 다음 속성을 가진다.

```text
color
width
opacity
pressure_enabled
tilt_enabled
blend_mode
cap
join
smoothing_level
```

도구별 기본 정책은 다음과 같다.

```text
Pen → 불투명, 필압 선택 가능
Pencil → 필압과 기울기 적용 가능
Marker → 넓은 폭, 낮은 압력 반응
Highlighter → 투명도 적용, 텍스트 가독성 유지
Brush → 굵기 변화 큼, 보간 강함
```

---

### 8.8 형광펜

사용자는 PDF나 노트 위에 텍스트가 보이도록 강조 표시를 하고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
투명도 적용
Multiply 계열 blend mode 지원
직선 보정 옵션
텍스트 영역에 맞춘 스냅 옵션
형광펜 stroke 별도 레이어 관리
```

형광펜은 일반 펜과 다른 레이어에서 관리한다.

```text
Highlight Layer
Writing Layer
```

PDF 텍스트 위 형광펜은 원본 PDF를 직접 수정하지 않고 별도 주석 데이터로 저장한다.

---

### 8.9 지우개

사용자는 정확하고 예측 가능한 지우개를 원한다.

지우개 종류는 다음과 같다.

```text
전체 스트로크 지우개
부분 지우개
영역 지우개
선택 항목 삭제
```

초기 구현은 전체 스트로크 지우개를 우선한다.

부분 지우개 구현 항목은 다음과 같다.

```text
선분과 원의 충돌 검사
충돌 구간 계산
Stroke 분할
분할된 Stroke ID 재생성
Undo 복원 데이터 저장
```

지우개 옵션은 다음과 같다.

```text
size
hardness
erase_highlighter
erase_pen
erase_selected_only
```

---

### 8.10 올가미 선택

사용자는 필기를 선택해서 이동, 삭제, 크기 조절, 색상 변경을 하고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
올가미 경로 저장
폐곡선 생성
Stroke bounding box와 충돌 검사
Stroke point 내부 포함률 계산
선택된 Stroke ID 저장
선택 영역 이동
선택 영역 크기 조절
선택 영역 회전
선택 영역 복사
선택 영역 삭제
선택 Stroke 색상 변경
선택 Stroke 두께 변경
```

선택 판정 기준은 다음과 같다.

```text
Stroke 중심점이 올가미 내부에 있는지 검사
StrokePoint 중 일정 비율 이상이 내부에 있는지 검사
Stroke Bounding Box가 올가미 영역과 겹치는지 검사
```

초기 버전에서는 Bounding Box와 중심점 검사를 사용한다.

---

### 8.11 손글씨 편집

사용자는 필기를 단순 그림이 아니라 편집 가능한 글처럼 다루고 싶어 할 수 있다.

엔진 구현 항목은 다음과 같다.

```text
선택된 Stroke 그룹화
단어 단위 bounding box 저장
줄 단위 bounding box 저장
선택 영역 재배치
줄 간격 조정
라인 정렬
필기 색상 변경
필기 두께 변경
```

고급 기능은 다음과 같다.

```text
손글씨 OCR 결과 연결
단어 단위 선택
문장 단위 재배치
손글씨를 텍스트로 변환
```

초기 버전에서는 OCR 없이 Stroke 그룹과 bounding box 기반 편집부터 구현한다.

---

### 8.12 도형 보정

사용자는 대충 그린 선, 원, 사각형, 화살표를 깔끔한 도형으로 바꾸고 싶어 한다.

지원 도형은 다음과 같다.

```text
직선
원
타원
사각형
삼각형
화살표
다각형
```

엔진 구현 항목은 다음과 같다.

```text
Stroke 형태 분석
시작점과 끝점 거리 계산
곡률 계산
bounding box 계산
도형 후보 점수 계산
도형으로 변환
원본 stroke 보관
Undo 복원
```

처리 방식은 다음과 같다.

```text
사용자가 stroke를 끝냄
  ↓
shape_recognizer가 도형 후보 계산
  ↓
후보 점수가 기준 이상이면 도형 보정 제안
  ↓
사용자 설정에 따라 자동 변환 또는 수동 변환
```

---

### 8.13 PDF 필기와 주석

사용자는 PDF, 강의자료, 논문, 교재 위에 직접 필기하고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
PDF page_id와 필기 page_id 매핑
PDF 페이지 크기 저장
PDF 회전 상태 저장
PDF 확대 축소 좌표 변환
PDF 위 필기 레이어 저장
PDF 원본과 필기 데이터 분리
PDF 내보내기용 annotation model 생성
```

PDF 주석 종류는 다음과 같다.

```text
Ink annotation
Highlight
Underline
Strikethrough
Squiggly
Free text
Sticky note
Shape
Arrow
Stamp
```

기본 정책은 다음과 같다.

```text
원본 PDF는 수정하지 않는다
필기 데이터는 별도 JSON 또는 전용 note data로 저장한다
사용자 요청 시에만 PDF로 병합 내보내기를 수행한다
DRM 우회 기능은 구현하지 않는다
암호화된 PDF 강제 해제 기능은 구현하지 않는다
```

---

### 8.14 손글씨 검색

사용자는 손으로 쓴 내용을 검색하고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
Stroke bounding box 저장
Stroke 그룹화
줄 단위 영역 저장
OCR 결과 저장
OCR confidence 저장
검색 인덱스 생성
page_id와 검색 결과 연결
검색어 하이라이트용 위치 반환
```

Rust 엔진 자체가 OCR 모델을 반드시 포함할 필요는 없다.

권장 구조는 다음과 같다.

```text
Rust Engine → Stroke와 영역 데이터 관리
OCR Module → 손글씨 인식 수행
Search Module → 인식 결과 인덱싱
Frontend → 검색 결과 표시
```

OCR 결과 데이터 예시는 다음과 같다.

```json
{
  "page_id": "page_1",
  "block_id": "block_1",
  "text": "반도체 공정",
  "confidence": 0.92,
  "bbox": {
    "x": 120.0,
    "y": 300.0,
    "width": 240.0,
    "height": 56.0
  },
  "stroke_ids": ["stroke_1", "stroke_2", "stroke_3"]
}
```

---

### 8.15 손글씨 텍스트 변환

사용자는 필기한 내용을 일반 텍스트로 바꾸고 싶어 할 수 있다.

엔진 구현 항목은 다음과 같다.

```text
선택 영역의 stroke_ids 추출
선택 영역 bounding box 계산
OCR 요청용 데이터 생성
OCR 결과 수신
원본 stroke와 변환 텍스트 연결
변환 텍스트 삽입 위치 계산
Undo 복원
```

초기 버전에서는 OCR 엔진을 외부 모듈로 두고, Rust 엔진은 OCR 결과 저장과 연결만 담당한다.

---

### 8.16 녹음 연동

사용자는 강의나 회의에서 필기한 시점과 녹음 시점을 함께 보고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
stroke 생성 timestamp 저장
audio_session_id 저장
audio_time_offset 저장
stroke와 audio timestamp 연결
재생 시점 기준 stroke 탐색
stroke 선택 시 녹음 위치 반환
```

데이터 구조 예시는 다음과 같다.

```json
{
  "stroke_id": "stroke_1",
  "page_id": "page_1",
  "audio_session_id": "audio_001",
  "audio_time_ms": 125340
}
```

Rust 엔진은 오디오 녹음 자체를 담당하지 않는다. 엔진은 필기 시점과 녹음 시점의 연결 데이터만 관리한다.

---

### 8.17 페이지와 노트 정리

사용자는 필기 데이터를 페이지, 노트, 폴더 단위로 정리하고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
document_id
section_id
page_id
page_order
page_template
page_size
page_rotation
page_background
page_tags
```

페이지 작업은 다음을 지원한다.

```text
페이지 추가
페이지 삭제
페이지 복제
페이지 순서 변경
페이지 크기 변경
페이지 템플릿 변경
페이지별 필기 데이터 이동
```

페이지 삭제는 실수 복구를 위해 즉시 영구 삭제하지 않는다.

```text
soft delete
trash state
restore page
permanent delete
```

---

### 8.18 템플릿과 배경지

사용자는 줄 노트, 모눈 노트, 무지, 플래너 같은 배경을 원한다.

엔진 구현 항목은 다음과 같다.

```text
template_id
template_type
background_color
line_spacing
grid_size
margin
page_ratio
```

템플릿 종류는 다음과 같다.

```text
Blank
Lined
Grid
Dot
Cornell
Planner
PDF Background
Image Background
```

배경은 필기 stroke와 분리한다.

```text
Background Layer
Writing Layer
Highlight Layer
Selection Layer
Preview Layer
```

---

### 8.19 내보내기

사용자는 필기 결과를 다른 사람에게 공유하고 싶어 한다.

엔진 구현 항목은 다음과 같다.

```text
PDF export data 생성
PNG export data 생성
SVG export data 생성
JSON export
페이지 범위 선택
필기 포함 여부 선택
배경 포함 여부 선택
형광펜 포함 여부 선택
OCR 텍스트 포함 여부 선택
```

주의할 점은 다음과 같다.

```text
Rust 엔진은 내보내기용 데이터 모델을 만든다
실제 파일 생성은 별도 export module 또는 프론트에서 처리할 수 있다
PDF 원본 병합은 사용자 요청이 있을 때만 수행한다
```

---

### 8.20 오프라인 사용

사용자는 네트워크 없이도 필기할 수 있어야 한다.

엔진 구현 항목은 다음과 같다.

```text
로컬 저장 우선
네트워크 없는 상태에서도 필기 가능
자동 저장 큐
저장 실패 시 재시도
문서 손상 방지
임시 저장
복구 파일
```

저장 전략은 다음과 같다.

```text
입력 중에는 메모리에 stroke 유지
PointerUp 이후 operation log 기록
주기적으로 snapshot 저장
앱 종료 전 flush
비정상 종료 시 operation log로 복구
```

---

### 8.21 동기화

사용자는 여러 기기에서 같은 노트를 보고 싶어 할 수 있다.

엔진 구현 항목은 다음과 같다.

```text
operation_id
device_id
document_version
page_version
created_at
updated_at
operation_log
conflict_resolver
```

동기화는 초기 버전 필수 기능이 아니다. 다만 나중에 확장할 수 있도록 operation log 구조를 미리 둔다.

충돌 처리 방향은 다음과 같다.

```text
서로 다른 stroke 추가는 병합
같은 stroke 수정 충돌은 최신 operation 우선
삭제된 stroke 수정 충돌은 사용자 확인 필요
페이지 순서 충돌은 version 기준 정렬
```

---

### 8.22 협업 필기

사용자는 팀 회의나 수업에서 실시간 공동 필기를 원할 수 있다.

엔진 구현 항목은 다음과 같다.

```text
사용자별 stroke owner 저장
operation log 기반 변경 전달
cursor 위치 공유
selection owner 관리
동시 편집 충돌 방지
```

협업은 고급 기능으로 분리한다.

```text
MVP 제외
V2 이후 검토
엔진 데이터 구조는 operation 기반으로 준비
```

---

### 8.23 접근성

필기앱은 펜만으로 동작하면 안 된다. 키보드, 마우스, 터치, 보조 기술 사용도 고려해야 한다.

엔진 구현 항목은 다음과 같다.

```text
마우스 입력 지원
터치 입력 지원
키보드 단축키를 위한 command API 제공
선택 영역 상태 반환
현재 도구 상태 반환
Undo, Redo 상태 반환
검색 결과 위치 반환
텍스트 대체 정보 연결
```

프론트엔드에서 접근성 UI를 구현할 수 있도록 Rust 엔진은 상태 정보를 명확히 제공한다.

---

## 9. 입력 처리 구조

프론트엔드에서 입력 이벤트를 Rust 엔진으로 전달한다.

```text
PointerDown
PointerMove
PointerUp
PointerCancel
PointerHover
PointerEnter
PointerLeave
ToolChanged
StyleChanged
PageChanged
ViewportChanged
```

입력 이벤트에는 다음 정보가 포함된다.

```text
document_id
page_id
pointer_id
pointer_type
x
y
pressure
tilt_x
tilt_y
azimuth
altitude
twist
timestamp
tool_type
scale
offset_x
offset_y
contact_width
contact_height
is_primary
```

Rust 엔진은 입력 이벤트를 받아 현재 도구 상태에 따라 처리한다.

```text
펜 선택 상태 → StrokeBuilder에 좌표 추가
형광펜 선택 상태 → 투명도 있는 Stroke 생성
지우개 선택 상태 → Stroke 충돌 검사 후 삭제 또는 분할
올가미 선택 상태 → 선택 영역 생성 후 Stroke 포함 여부 판정
도형 도구 상태 → 도형 후보 생성
텍스트 도구 상태 → 텍스트 박스 메타데이터 생성
```

---

## 10. 주요 데이터 구조

### StrokePoint

필기 좌표 하나를 표현한다.

```text
x
y
pressure
timestamp
speed
tilt_x
tilt_y
azimuth
altitude
twist
```

### Stroke

하나의 필기 선을 표현한다.

```text
stroke_id
page_id
tool_type
style
points
bounding_box
created_at
updated_at
audio_time_ms
owner_id
```

### StrokeStyle

펜 스타일 정보를 표현한다.

```text
color
width
opacity
blend_mode
is_highlighter
pressure_enabled
tilt_enabled
smoothing_level
```

### PageData

한 페이지의 필기 데이터를 표현한다.

```text
page_id
width
height
rotation
template_id
background
strokes
annotations
selected_stroke_ids
```

### DocumentData

전체 문서의 필기 데이터를 표현한다.

```text
document_id
title
pages
created_at
updated_at
storage_version
source_pdf_id
```

### AnnotationData

PDF 또는 문서 주석을 표현한다.

```text
annotation_id
page_id
annotation_type
target_rect
content
style
created_at
updated_at
```

---

## 11. 펜 처리 흐름

```text
PointerDown
  ↓
팜 리젝션 판단
  ↓
새 Stroke 생성
  ↓
PointerMove
  ↓
좌표 누적
  ↓
입력 이벤트 병합
  ↓
Stroke 보간
  ↓
Stroke 미리보기 데이터 생성
  ↓
Dirty Region 계산
  ↓
RenderPacket 반환
  ↓
PointerUp
  ↓
Stroke 확정
  ↓
PageData에 저장
  ↓
OperationLog 기록
  ↓
Undo 명령 등록
```

---

## 12. 스트로크 보간

필기감을 좋게 만들기 위해 입력 좌표를 그대로 선으로 연결하지 않는다.

보간 처리 대상은 다음과 같다.

```text
좌표 간격 보정
곡선 부드럽게 처리
필압 기반 두께 조정
속도 기반 두께 조정
튀는 좌표 제거
짧은 stroke 안정화
긴 stroke 단순화
```

적용 가능한 방식은 다음과 같다.

```text
Catmull-Rom Spline
Bezier Curve
Moving Average
Pressure Smoothing
Velocity Smoothing
Ramer-Douglas-Peucker Simplification
```

초기 버전에서는 Moving Average와 Catmull-Rom Spline 조합을 사용한다.

---

## 13. 지우개 처리 구조

지우개는 두 가지 방식으로 나눈다.

### 전체 스트로크 지우개

지우개 영역과 닿은 Stroke 전체를 삭제한다.

```text
빠름
구현 쉬움
필기앱 초기 버전에 적합
```

### 부분 지우개

지우개 영역과 닿은 Stroke 일부만 삭제한다.

```text
정밀함
구현 난이도 높음
Stroke 분할 필요
```

초기 버전에서는 전체 스트로크 지우개를 먼저 구현한다. 이후 부분 지우개를 추가한다.

---

## 14. 지우개 충돌 판정

지우개 충돌 판정은 다음 기준으로 수행한다.

```text
지우개 중심 좌표
지우개 반지름
StrokePoint 좌표
Stroke 선분
Stroke bounding box
거리 계산
```

충돌 조건은 다음과 같다.

```text
StrokePoint와 지우개 중심 거리 <= 지우개 반지름
```

부분 지우개에서는 선분과 원의 충돌을 계산한다.

---

## 15. 확대 축소 좌표 변환

프론트엔드 화면 좌표와 실제 페이지 좌표를 분리해야 한다.

```text
screen_x
screen_y
scale
offset_x
offset_y
```

페이지 좌표 변환 공식은 다음과 같다.

```text
page_x = (screen_x - offset_x) / scale
page_y = (screen_y - offset_y) / scale
```

Rust 엔진은 모든 Stroke를 페이지 좌표 기준으로 저장한다.

화면 확대, 축소, 이동이 바뀌어도 저장된 필기 데이터는 변하지 않는다.

---

## 16. Undo, Redo 구조

Undo, Redo는 Command 패턴으로 관리한다.

명령 종류는 다음과 같다.

```text
AddStrokeCommand
DeleteStrokeCommand
SplitStrokeCommand
UpdateStrokeCommand
MoveSelectionCommand
ResizeSelectionCommand
RotateSelectionCommand
ChangeStyleCommand
AddAnnotationCommand
DeleteAnnotationCommand
ClearPageCommand
AddPageCommand
DeletePageCommand
ReorderPageCommand
```

각 명령은 다음 기능을 가진다.

```text
execute
undo
redo
serialize
```

처리 흐름은 다음과 같다.

```text
사용자 동작 발생
  ↓
Command 생성
  ↓
execute 실행
  ↓
Undo Stack에 저장
  ↓
OperationLog에 기록
  ↓
Redo Stack 초기화
```

---

## 17. 저장 구조

필기 데이터는 플랫폼 독립 형식으로 저장한다.

초기 저장 형식은 JSON이다. 대용량 문서에서는 이진 포맷 또는 압축 포맷을 추가로 검토한다.

```json
{
  "document_id": "document_001",
  "storage_version": "1.0.0",
  "pages": [
    {
      "page_id": "page_001",
      "width": 1080,
      "height": 1920,
      "rotation": 0,
      "template_id": "grid",
      "strokes": [
        {
          "stroke_id": "stroke_001",
          "tool_type": "pen",
          "style": {
            "color": "#000000",
            "width": 4.0,
            "opacity": 1.0,
            "pressure_enabled": true,
            "tilt_enabled": false
          },
          "points": [
            {
              "x": 100.0,
              "y": 200.0,
              "pressure": 0.7,
              "timestamp": 1000
            }
          ]
        }
      ],
      "annotations": []
    }
  ]
}
```

---

## 18. 렌더링 데이터 구조

Rust 엔진은 직접 화면을 그리지 않고 렌더링에 필요한 데이터를 프론트엔드에 전달한다.

```text
RenderPacket
  ↓
RenderLayer
  ↓
RenderItem
  ↓
Stroke Render Data
```

RenderItem에는 다음 정보가 포함된다.

```text
stroke_id
tool_type
points
color
width
opacity
blend_mode
bounding_box
is_preview
```

프론트엔드는 이 데이터를 받아 자신이 사용하는 렌더러로 그린다.

```text
Flutter → CustomPaint Canvas
Web → Canvas 또는 SVG
Windows Native → Direct2D, Skia, Win2D
React Native → Skia Renderer
```

---

## 19. 레이어 구조

필기앱은 여러 레이어로 구성한다.

```text
Background Layer
PDF 또는 템플릿 이미지

PDF Annotation Layer
PDF 텍스트 마크업과 주석

Highlight Layer
형광펜 필기

Writing Layer
일반 펜 필기

Shape Layer
도형

Text Layer
텍스트 박스

Selection Layer
올가미 선택 영역

Preview Layer
현재 그리고 있는 Stroke
```

Rust 엔진은 데이터의 tool_type과 annotation_type을 기준으로 어떤 레이어에 그릴지 결정한다.

---

## 20. FFI 구성

Flutter와 Rust는 FFI 또는 flutter_rust_bridge로 연결한다.

프론트엔드에서 호출할 주요 함수는 다음과 같다.

```text
engine_create
engine_destroy
engine_set_tool
engine_set_style
engine_handle_pointer_event
engine_handle_viewport_changed
engine_get_render_packet
engine_get_page_data
engine_undo
engine_redo
engine_save_document
engine_load_document
engine_clear_page
engine_add_page
engine_delete_page
engine_reorder_page
engine_get_search_index_data
engine_apply_ocr_result
engine_export_model
```

프론트엔드별 연결 코드는 ffi 모듈 하위에서 분리한다.

```text
flutter_bridge.rs
wasm_bridge.rs
native_bridge.rs
```

---

## 21. 엔진 상태 구조

엔진 내부 상태는 다음과 같이 구성한다.

```text
WritingEngine
  current_document
  current_page_id
  current_tool
  current_style
  active_stroke_builder
  selection_state
  hover_state
  undo_redo_manager
  operation_log
  viewport
  render_cache
  search_index
```

---

## 22. 성능 최적화 기준

필기 엔진은 실시간 반응성이 중요하다.

우선순위는 다음과 같다.

```text
입력 지연 최소화
불필요한 전체 재렌더링 방지
페이지별 Stroke 분리 관리
화면에 보이는 Stroke만 렌더링
Stroke Bounding Box 캐싱
지우개 충돌 검사 범위 축소
대용량 JSON 저장 최적화
Adapter 호출 횟수 최소화
렌더링 패킷 증분 업데이트
입력 중 무거운 저장 작업 금지
비동기 저장 큐 사용
```

성능을 위해 다음 구조를 사용한다.

```text
Dirty Region
Render Cache
Spatial Index
Operation Log
Incremental RenderPacket
```

---

## 23. 구현 우선순위

### MVP

```text
펜 필기
형광펜 필기
전체 스트로크 지우개
페이지별 Stroke 저장
Undo, Redo
JSON 저장
JSON 불러오기
프론트엔드 독립 렌더링 데이터 전달
Flutter Adapter 구현
기본 좌표 변환
```

### V1

```text
부분 지우개
올가미 선택
선택 Stroke 이동
선택 Stroke 삭제
필압 기반 두께 조정
Stroke 보간 고도화
PDF 페이지별 필기 매핑
렌더링 캐시
페이지 추가, 삭제, 복제
템플릿 배경
```

### V2

```text
도형 보정
선택 Stroke 크기 조절
선택 Stroke 회전
손글씨 OCR 결과 연결
손글씨 검색
PDF 주석 타입 확장
내보내기 모델
자동 저장과 복구
```

### V3

```text
손글씨 텍스트 변환
녹음 시점 연동
WebAssembly Adapter
Windows Native Adapter
동기화용 operation log
협업 필기 기반 구조
필기 모드 touch 전체 차단 정책 고도화
Hover 미리보기
기울기 기반 브러시
```

---

## 24. 라이선스와 법적 리스크 방지 원칙

이 프로젝트는 라이선스와 법적 문제가 발생하지 않도록 다음 원칙을 따른다.

```text
출처가 불명확한 코드 사용 금지
라이선스가 없는 GitHub 코드 복사 금지
상업적 사용이 제한된 라이브러리 사용 금지
GPL, AGPL 계열 라이브러리 사용 금지
라이선스 확인이 안 된 폰트 사용 금지
라이선스 확인이 안 된 아이콘, 이미지, 템플릿 사용 금지
DRM 우회 기능 구현 금지
사용자 동의 없는 필기 데이터 외부 전송 금지
사용자 동의 없는 PDF, 이미지, 필기 데이터 수집 금지
```

Rust 엔진은 직접 작성한 코드와 라이선스가 확인된 의존성만 사용한다.

---

## 25. 허용 라이선스 정책

기본적으로 다음 계열의 오픈소스 라이선스만 사용한다.

```text
MIT
Apache-2.0
BSD-2-Clause
BSD-3-Clause
ISC
Zlib
Unicode-3.0
```

주의해서 검토해야 하는 라이선스는 다음과 같다.

```text
MPL-2.0
LGPL
EPL
CDDL
CC 계열 라이선스
```

사용하지 않는 라이선스는 다음과 같다.

```text
GPL
AGPL
상업적 사용 금지 라이선스
수정 금지 라이선스
출처 불명 라이선스
커스텀 라이선스
```

단, 반드시 사용해야 하는 라이브러리가 위 제한 라이선스를 가진 경우에는 법률 검토 후 사용 여부를 결정한다.

---

## 26. 의존성 관리 기준

Rust 의존성은 Cargo.toml 기준으로 관리한다.

모든 외부 라이브러리는 다음 항목을 확인해야 한다.

```text
라이브러리 이름
버전
라이선스
SPDX Identifier
저장소 URL
상업적 사용 가능 여부
특허 조항 여부
대체 가능한 라이브러리 존재 여부
```

배포 전에는 다음 파일을 포함한다.

```text
LICENSE
THIRD_PARTY_NOTICES.md
DEPENDENCY_LICENSES.md
```

권장 점검 도구는 다음과 같다.

```text
cargo-deny
cargo-about
cargo-audit
```

---

## 27. PDF 관련 법적 기준

PDF 필기 기능은 사용자가 직접 보유하거나 사용할 권한이 있는 문서 위에 주석을 추가하는 기능으로 제한한다.

금지 사항은 다음과 같다.

```text
PDF DRM 우회
암호화 문서 강제 해제
저작권 보호 문서 무단 복제
PDF 본문 무단 추출 후 외부 전송
사용자 문서 서버 자동 업로드
사용자 동의 없는 OCR 처리
```

허용 범위는 다음과 같다.

```text
사용자가 직접 선택한 PDF 열기
PDF 위에 별도 필기 레이어 저장
원본 PDF를 수정하지 않고 주석 데이터 분리 저장
사용자 요청 시에만 내보내기
로컬 우선 저장
```

---

## 28. 폰트, 아이콘, 이미지 사용 기준

앱에서 사용하는 폰트, 아이콘, 이미지, 템플릿은 라이선스가 명확해야 한다.

```text
직접 제작한 리소스 사용
상업적 사용 가능한 오픈 라이선스 리소스 사용
라이선스 문서 보관
출처와 저작권자 기록
배포 시 고지문 포함
```

금지 사항은 다음과 같다.

```text
유료 폰트 무단 포함
앱 아이콘 무단 복사
다른 필기앱 UI 리소스 복사
인터넷 이미지 무단 사용
저작권 표시 제거
```

---

## 29. 개인정보와 필기 데이터 보호 기준

필기 데이터는 개인의 학습 내용, 문서 내용, 서명, 메모를 포함할 수 있으므로 개인정보에 준해 관리한다.

기본 원칙은 다음과 같다.

```text
로컬 우선 저장
클라우드 동기화는 사용자 선택 사항으로 제공
외부 전송 전 명시적 동의 받기
필기 데이터 암호화 옵션 제공
계정 삭제 시 데이터 삭제 기능 제공
분석 목적 수집 금지
광고 목적 사용 금지
제3자 제공 금지
```

서버 동기화 기능을 추가할 경우 다음 문서를 제공해야 한다.

```text
개인정보처리방침
서비스 이용약관
데이터 보관 기간
삭제 요청 절차
외부 제공 여부
```

---

## 30. 법적 면책과 검토 기준

이 문서는 개발 단계의 기술 및 라이선스 관리 기준이다. 법률 자문을 대체하지 않는다.

상용 배포 전에는 다음 항목을 최종 검토한다.

```text
사용 라이브러리 라이선스 목록
제3자 고지문
앱 자체 라이선스
PDF 처리 방식
폰트와 이미지 라이선스
개인정보처리방침
서비스 이용약관
클라우드 저장 정책
국가별 배포 규정
```

목표는 법적 문제가 발생하지 않도록 위험한 요소를 설계 단계에서 제거하는 것이다.

---

## 31. 최종 엔진 요구사항 체크리스트

```text
프론트엔드 독립 구조인가
입력 이벤트 모델이 표준화되어 있는가
화면 좌표와 페이지 좌표가 분리되어 있는가
필압과 기울기 값을 저장할 수 있는가
팜 리젝션 전체 터치 차단이 가능한가
저지연 preview stroke를 반환하는가
전체 지우개와 부분 지우개를 확장할 수 있는가
올가미 선택과 편집이 가능한가
도형 보정 구조가 있는가
PDF 주석 데이터 모델이 있는가
손글씨 검색용 메타데이터가 있는가
OCR 결과를 연결할 수 있는가
녹음 시간과 필기 stroke를 연결할 수 있는가
자동 저장과 복구 구조가 있는가
동기화 확장을 위한 operation log가 있는가
법적 리스크가 큰 의존성을 배제하는가
사용자 데이터 보호 원칙을 포함하는가
```

---

## 32. 최종 목표 구조

최종적으로 Rust 필기 엔진은 다음 기능을 제공한다.

```text
입력 처리
스트로크 생성
필기 보정
필압 처리
기울기 처리
팜 리젝션 전체 터치 차단
지우개 처리
선택 도구 처리
도형 보정
PDF 주석 데이터 관리
손글씨 검색 데이터 관리
OCR 결과 연결
녹음 시점 연결
좌표 변환
Undo, Redo
페이지별 데이터 관리
자동 저장과 복구
저장 데이터 생성
렌더링 데이터 생성
프론트엔드 독립 Adapter 구조
Flutter 연동
WebAssembly 확장 가능성
Windows Native 확장 가능성
라이선스 정책 준수
법적 리스크 최소화
```

프론트엔드는 UI와 화면 표시만 담당하고, Rust는 필기 데이터와 엔진 로직을 담당한다.

이 구조를 사용하면 Flutter 앱에서도 독립적인 고성능 필기 엔진을 만들 수 있고, 이후 프론트엔드가 변경되어도 Rust 필기 엔진의 핵심 로직을 계속 재사용할 수 있다.
