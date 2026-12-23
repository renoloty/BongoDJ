# web/dev — mock helper, fixture, Web MIDI test

Công cụ dev cho BongoDJ. Không framework, không npm, chỉ Node built-ins.

## Fixture

```bash
node web/dev/gen_synthetic.js
```

Ghi `web/dev/fixtures/synthetic.jsonl` (~60 giây, ~950 dòng, deterministic).
Mỗi dòng là một payload SSE đúng contract PLAN §4; dòng đầu là
`{"type":"device","connected":true,"name":"DDJ-FLX4"}`.
Script in số dòng, thời lượng, và danh sách control ID còn thiếu
(phải là `[]`). File phủ đủ **65 control ID**, có raw hex, pad có
`mode` + `shift`, jog rel ±1..±8, EQ sweep 0.5 → 0.9 → 0.5,
crossfader trái → phải, pad drumming cách nhau 80–150 ms, cả 2 deck.

## Replay server

```bash
node web/dev/replay.js web/dev/fixtures/synthetic.jsonl --loop
node web/dev/replay.js --port 7777 --speed 2 --loop     # fixture mặc định
```

- `GET /events` — SSE giống helper Rust: snapshot ngay khi kết nối
  (giá trị gần nhất của control `abs`/`btn`), sau đó phát event đúng
  khoảng cách `t`, `: ping` mỗi 15 s, nhiều client cùng lúc.
- `GET /monitor` — trang monitor; `/monitor/*` phục vụ asset cùng thư mục.
- `GET /overlay` — `web/overlay/index.html` nếu WP2 đã có; `/overlay/*` asset.
- Các path khác map trực tiếp từ thư mục gốc dự án; `..` bị chặn.
- `--loop` lặp fixture, `--speed` đổi tốc độ (1 = thời gian thật).

Mở http://127.0.0.1:7777/monitor. Bảng chia Deck 1 / Mixer / Deck 2 /
FX·Browse, abs hiện thanh %, btn/touch sáng khi 1, rel hiện tổng tích luỹ
và nháy theo delta, pad hiện mode + shift. Log 200 event gần nhất có raw hex,
Pause/Clear; header đo FPS và event/giây.

Khi helper Rust chạy thật, monitor dùng cùng URL `/monitor` và `/events`,
không cần sửa gì.

## Web MIDI test (WP5)

Mở `web/dev/webmidi-test.html` bằng Chrome/Edge, trực tiếp bằng `file://`
hoặc qua replay: http://127.0.0.1:7777/web/dev/webmidi-test.html.

Trang liệt kê input port, tự chọn cổng tên chứa `DDJ-FLX4`, in
timestamp + raw hex + status/data1/data2 + decoded. Nếu mở cổng thất bại
(port bị chiếm độc quyền) trang hiện banner đỏ kèm tên lỗi. OBS Browser
Source không có Web MIDI — chỉ dùng Chrome/Edge.

## Ghi chú

- Kind của từng ID trong fixture: nút/pad/load/fx_* = `btn`,
  `jog_touch_*` = `touch`, `jog_*`/`jog_edge_*`/`browse` = `rel`,
  fader/núm = `abs`. Monitor nhận kind từ event nên không phụ thuộc bảng này.
- Snapshot chỉ gửi `abs`/`btn` (đúng PLAN §4), không gửi `rel`/`touch`.
- `web/dev/fixtures/` do WP3 tạo; fixture thật của WP5 nằm ở `fixtures/` gốc.
