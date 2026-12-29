# BongoDJ — Contracts

Gom từ PLAN mục 2/4 và từ code (`helper/src/map.rs`, `web/overlay/*.js`). Khi lệch nhau, **code là chuẩn**; sửa file này theo.

## 1. HTTP (helper, `127.0.0.1:<port>`, mặc định 7777)

| Đường dẫn | Nội dung |
|---|---|
| `GET /overlay` | `web/overlay/index.html` |
| `GET /monitor` | `web/monitor/index.html` |
| `GET /web/**`, `GET /skins/**` | File tĩnh. Mặc định lấy từ bản nhúng trong exe; có `--root <dir>` thì đọc từ đĩa |
| `GET /events` | SSE. Mỗi `data:` là 1 JSON. Gửi `snapshot` ngay khi kết nối, ping `: ping` mỗi 15 s |
| `GET /api/settings` | Trả `{"bgWhite":false,"bgStyle":"sticker","headMode":"idle","audioDevice":"","idleStrength":1,"musicStrength":1}` (JSON, có `Access-Control-Allow-Origin: *`) |
| `GET /api/settings?bgWhite=1\|0\|true\|false&bgStyle=card\|sticker` | Đặt một hoặc cả hai khoá, trả JSON mới, phát event `settings` tới mọi client SSE. Có giá trị lạ → 400 và **không đổi gì** |
| `GET /api/settings?headMode=off\|idle\|music` | Kiểu gật gù của mèo (WP9) |
| `GET /api/settings?idleStrength=<0..3>&musicStrength=<0..3>` | (WP10, WP11 nới tới 3) Độ mạnh gật bình thường / độ nhạy gật theo nhạc. Số thực, 1 = mặc định (100%), 0 = không gật, 3 = gấp ba. Ngoài khoảng hoặc không phải số → 400 |
| `GET /api/settings?audioDevice=<chuỗi, URL-encode>` | Tên (một phần) thiết bị **phát** âm thanh để thu loopback khi `headMode=music`. Rỗng = tự chọn: thiết bị có tên chứa `DDJ-FLX4`, không có thì thiết bị mặc định |
| `GET /api/audio/devices` | WP11: `{"devices":["Speakers (Realtek(R) Audio)",…],"inputs":["Microphone Array (…)","CABLE Output (VB-Audio…)",…],"active":"…"\|null,"activeKind":"loopback"\|"input"\|null}`. `devices` = thiết bị phát (thu loopback), `inputs` = thiết bị thu (micro, line-in, cáp ảo). `audioDevice` bắt đầu bằng `in:` thì mở thiết bị **thu** có tên chứa phần sau, không có tiền tố thì là loopback như cũ |

Helper giữ `settings` trong bộ nhớ (mất khi tắt app). Cờ `--white` cho `bgWhite = true` lúc khởi động; `--white-style card|sticker` (mặc định `sticker`) đặt `bgStyle`. `--head off|idle|music` (mặc định `idle`), `--audio-device <chuỗi>`, `--idle-strength <0..3>`, `--music-strength <0..3>` (mặc định 1). WP11 dev: `--record-audio <file.wav>` (ghi lại đúng âm thanh helper đang thu, khi `headMode=music`), `--analyze-audio <file.wav>` (chạy bộ dò nhịp offline trên file, in BPM/conf theo thời gian rồi thoát). Helper **chỉ thu âm khi `headMode=music`** (đổi sang mode khác thì dừng thu). Event `settings` **không** ghi vào file `--record`.

## 2. Event (JSON trên SSE và trong file `.jsonl` ghi/phát lại)

```json
{"type":"snapshot","t":4258.1,"controls":{"xfader":0.5,"eq_hi_1":0.73},"settings":{"bgWhite":false,"bgStyle":"sticker"}}
{"type":"settings","bgWhite":true,"bgStyle":"card","headMode":"music","audioDevice":"","idleStrength":1,"musicStrength":1.4}
{"type":"beat","t":52310.4,"bpm":124.0,"conf":0.82,"phase":0}
{"type":"audio","active":true,"device":"Speakers (DDJ-FLX4)","level":0.41}
{"type":"device","connected":true,"name":"DDJ-FLX4"}
{"type":"ev","t":1234.56,"id":"jog_1","kind":"rel","v":-3,"raw":[176,33,61]}
{"type":"ev","t":1235.10,"id":"pad_1_3","kind":"btn","v":1,"mode":"hotcue","shift":false,"raw":[151,0,127]}
```

- `t`: ms, đồng hồ đơn điệu tính từ lúc helper khởi động. Ở chế độ `--replay`, `t` trong file chỉ dùng để giữ nhịp, event phát ra mang `t` theo thời gian chạy của helper.
- `kind`: `btn` (1/0), `touch` (1/0), `abs` (0..1, đã ghép 14-bit MSB/LSB), `rel` (delta có dấu).
- `raw`: mảng 3 byte MIDI gốc (status, data1, data2). Tuỳ chọn.
- `mode`, `shift`: chỉ có ở pad.
- `beat` (WP9, chỉ khi `headMode=music`): phát đúng lúc có phách. `bpm` ước lượng (60–200), `conf` 0..1 độ tin cậy, `phase` = số thứ tự phách trong ô nhịp 4/4 (0..3, 0 = phách mạnh; ước lượng). Không ghi vào `--record`.
- `audio` (WP9): trạng thái thu âm, gửi khi đổi thiết bị/bắt đầu/dừng và ~4 lần/giây kèm `level` (RMS 0..1) để trang Setup vẽ đồng hồ mức. Không ghi vào `--record`. Snapshot có thêm `"audio":{"active":…,"device":…,"bpm":…}`.
- `snapshot.controls`: giá trị mới nhất của mọi control `abs`/`btn`/`touch` đã thấy.

### Control ID
`play_N cue_N sync_N shift_N loop_in_N loop_out_N reloop_N cue_hp_N padmode_N jog_touch_N jog_N jog_edge_N tempo_N trim_N eq_hi_N eq_mid_N eq_low_N filter_N vol_N pad_N_1..pad_N_8 load_N` (N = 1|2) ·
`xfader hp_mix fx_level fx_on fx_select fx_prev fx_next browse browse_push`

Helper phát mọi control. Overlay chỉ dùng: `play cue pad jog_touch jog jog_edge eq_hi eq_mid eq_low filter` (bảng `CONTROL_TABLE` trong `web/overlay/paw.js`). Cap fader/crossfader vẫn chạy theo `vol_N`/`xfader`.

## 3. `skins/<name>/skin.json`

Toạ độ tính theo pixel trên canvas `canvas` (mặc định 1600×900). **L/R = bên trái/phải màn hình.**

| Khoá | Ý nghĩa |
|---|---|
| `canvas` | `[w, h]` kích thước gốc của mọi PNG |
| `deckOnScreen` | Deck nào nằm bên nào: `{"1":"R","2":"L"}` (bàn quay về phía mèo) |
| `channelOnScreen` | Tương tự cho channel mixer |
| `jogs.{L,R}` | Elip mặt jog: `cx, cy, rx, ry, rot` (đĩa xoay theo `jog`) |
| `knobs.{L,R}` | Tâm núm `filter/low/mid/hi: [x,y]`, cùng `rx, ry` của cap theo phối cảnh |
| `faders.{L,R,x}` | Đường chạy cap: `from` (giá trị 0) → `to` (giá trị 1). `x` = crossfader, 0 = deck 1 |
| `paws.{L,R}.knobOffset` | Offset `{hi:[dx,dy], low:…, filter:…}` cho pose núm dùng chung. Bỏ trống khi đã có pose riêng `paw_<side>_knob_<band>.png` |
| `layers` | Thứ tự vẽ. Cũ: `deck_base`, `@moving`, `@face`, `@paws`. **WP9:** `@head` (= `cat_body` + mặt, cùng dịch/xoay theo gật gù), `desk`, `@moving`, `@buttons`, `@paws` |
| `head` (WP9) | `{"pivot":[x,y], "nodPx":6, "tiltDeg":2.5}`: tâm xoay (cổ, ngay mép bàn), biên độ gật ở mức 100%. WP10: biên độ thực = giá trị này × `idleStrength` hoặc × `musicStrength`, chặn cứng ở **3 × nodPx (dọc) / 2 × tiltDeg (xoay)** (WP11; art đã kiểm không hở khi dịch dọc tới 24 px, xoay 5°). Thiếu khoá này hoặc thiếu ảnh `cat_body` → không gật gù |
| `buttons.{L,R}` (WP9) | `{"play":[x,y],"cue":[x,y]}` tâm nút Play/Cue của deck nằm bên đó, cùng `r:[rx,ry]` elip nút |
| `capDepthScale` | Hệ số nén chiều sâu của cap theo phối cảnh bàn |

### Ảnh (PNG RGBA, cùng kích thước `canvas`)
`deck_base` · `face_{idle,vibe,hype,blink}` · `jog_platter knob_cap fader_cap xfader_cap` ·
`paw_{L,R}_{up,jog,scratch_a,scratch_b,knob_a,knob_b,knob_hi,knob_mid,knob_low,knob_filter}` ·
`paw_{L,R}_{fader,xfader}` (vẫn được tải nhưng không dùng sau khi tối giản mapping).
WP9: `cat_body` (mèo + tai nghe, không mặt, không bàn; kéo dài xuống dưới mép bàn ≥ 24 px để gật không hở) · `desk` (bàn + đường mép bàn, không có mèo; `cat_body` + `desk` chồng lên = `deck_base` cũ) · `paw_{L,R}_{play,cue}` (pose bấm nút) · `btn_glow` (sprite nhỏ, tâm = tâm ảnh, vẽ lên nút khi đang nhấn). Thiếu `paw_*_play/cue` thì bấm Play/Cue chân **giữ nguyên (không** về pose jog), chỉ nút sáng.
`bg_white_card`, `bg_white_sticker` (tuỳ chọn): nền trắng kiểu card bo góc / kiểu sticker ôm hình. Khi nền trắng bật, overlay vẽ ảnh `bg_white_<bgStyle>` **trước mọi layer**. Thiếu file thì tô `#FFFFFF` toàn canvas thay thế.

## 4. Tham số URL của overlay

`?skin=<name>` (mặc định `default`; bản nhúng chỉ có `default`, skin khác cần `--root`) · `?debug=1` · `?bg=<màu>` · `?src=<url SSE khác>` ·
`?head=off|idle|music`: ghim kiểu gật gù cho source này (WP9) · `?white=0|1|card|sticker`: ghim cho riêng source này, bỏ qua `settings` từ helper. `0` = tắt; `card`/`sticker` = bật với kiểu đó; `1` = bật, kiểu theo helper. Không có tham số thì theo `settings` của helper (snapshot + event `settings`), mặc định tắt, kiểu `sticker`.

## 5. Nhiều nhân vật (WP12, 2026-12-22)

Nhân vật có sẵn (id cố định, đúng thứ tự): `default` (Bongo Cat), `miku` (Miku), `hutao` (Hu Tao), `cheems` (Cheems).

**skin.json của nhân vật mới** chỉ ghi phần khác `default`:

```json
{"extends":"default","title":"Hu Tao","files":["cat_body","face_idle","face_blink","face_vibe","face_hype","bg_white_sticker"],
 "head":{"pivot":[800,501],"nodPx":6,"tiltDeg":2.5,"clip":[[0,0],[1600,0],[1600,637],[0,410]]}}
```

- `extends`: chỉ nhận `default`, 1 cấp. Gộp **nông**: khoá cấp cao nhất của skin con thay hẳn khoá cùng tên của `default`.
- `files`: tên ảnh (không đuôi) nằm trong thư mục skin con. Ảnh không có trong `files` lấy từ `/skins/default/`. Skin không có `extends` thì tải mọi ảnh từ thư mục của nó như cũ.
- `head.clip` (tuỳ chọn): đa giác toạ độ canvas. Lớp `@head` (cat_body + mặt) bị cắt theo đa giác này; đa giác **đứng yên**, không gật theo đầu. Không có `clip` thì vẽ như cũ.

**Settings:** thêm khoá `skin` (chuỗi id, mặc định `default`) vào `GET /api/settings`, event `settings` và `snapshot.settings`. Đặt bằng `/api/settings?skin=<id>`; id lạ → 400, không đổi gì. Cờ khởi động `--skin <id>`.
**Overlay:** `?skin=<tên>` ghim cho nguồn đó (thắng helper); không có thì theo `settings.skin` và **đổi ngay, không reload**.

## 6. App GUI (WP13, 2026-12-22)

- `bongodj.exe` mở cửa sổ native (egui). `--no-gui` chạy kiểu console như trước. `--list`, `--analyze-audio` luôn là console.
- GUI, `/setup` và `/api/settings` dùng chung một `Hub`: đổi ở đâu thì chỗ còn lại cập nhật ngay.
- **Lưu cài đặt:** `%APPDATA%\BongoDJ\settings.json`, đúng các khoá của `GET /api/settings`. Thứ tự ưu tiên: mặc định < file < cờ dòng lệnh. Ghi sau khi đổi 500 ms (ghi file tạm rồi rename). File hỏng/thiếu khoá/giá trị lạ → dùng mặc định cho khoá đó, không crash. Cờ ẩn `--config <path>` đổi chỗ lưu (cho test).
- Đóng cửa sổ = tắt app. Thu nhỏ thì overlay vẫn chạy bình thường.

## 7. Ngôn ngữ, cập nhật, khung cửa sổ (v1.0.0, 2026-12-23)

- **Settings:** thêm khoá `lang` (`en` mặc định, hoặc `vi`) vào `GET /api/settings`, event `settings`, `snapshot.settings` và `settings.json`. Đặt bằng `/api/settings?lang=en|vi`; giá trị lạ → 400, không đổi gì. Cờ khởi động `--lang en|vi`. App và `/setup` đổi ngay.
- **Cập nhật:** app đọc `https://api.github.com/repos/renoloty/BongoDJ/releases/latest` (không đăng nhập nên repo phải **public**). Release phải có tag `vX.Y.Z` lớn hơn bản đang chạy, không phải pre-release, và có file tên đúng `bongodj.exe`. Kiểm tra kích thước + SHA-256 (`digest`) trước khi thay exe; sai thì giữ nguyên bản cũ.
- `--after-update` (ẩn): bản mới tự được mở với cờ này sau khi cập nhật, chờ cổng tối đa 10 s.
- **Cửa sổ** không có thanh tiêu đề của Windows: header kéo cửa sổ, double-click để phóng to/khôi phục, có nút thu nhỏ/phóng to/đóng; kéo cạnh hoặc góc để đổi kích thước (`helper/src/gui/window.rs`).

## 8. Pad (WP14, 2026-12-24)

- Overlay và app dùng thêm control `pad_N_1..pad_N_8` (`kind: btn`), mọi `mode`/`shift` đều phản ứng như nhau. Chân của deck đó dùng pose `pad_1`..`pad_8`, cùng quy tắc ưu tiên/giữ như Play/Cue. Nhiều pad giữ cùng lúc: mọi pad đang giữ đều sáng, chân ở pad bấm sau cùng.
- **Ảnh:** `paw_{L,R}_pad_{1..8}` (full canvas), `pad_glow` (sprite nhỏ, tâm ảnh = tâm pad, nằm trong nhóm sprite `MOVING`). Thiếu ảnh pose thì chân **giữ nguyên** như Play/Cue, pad vẫn sáng. Thiếu `pad_glow` thì không vẽ sáng.
- **skin.json:** `"pads": {"L": {"1":[x,y], …, "8":[x,y]}, "R": {…}, "size":[40,23]}`. Skin thiếu `pads` vẫn chạy như cũ. `pad_glow` vẽ trong layer `@buttons`.
- Pad 1–4 là hàng xa mèo (sát đĩa), 5–8 là hàng sát mèo; pad 1 và 5 nằm bên **phải màn hình** (bên trái của DJ, cạnh nút Cue).
