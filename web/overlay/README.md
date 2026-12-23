# BongoDJ overlay (WP2)

Overlay Canvas 2D cho OBS Browser Source: mèo Bongo Cat đánh DJ theo event SSE của helper
(`PLAN.md` §4) và file `skins/<skin>/skin.json`. Không framework, không build, không npm.

## Chạy thử

```bash
# terminal 1 — server giả + fixture tổng hợp (đổi port nếu 7777 đang bận)
node web/dev/replay.js web/dev/fixtures/synthetic.jsonl --loop --port 7788

# terminal 2
curl http://127.0.0.1:7788/overlay
# mở http://127.0.0.1:7788/overlay?debug=1
```

OBS: Browser Source 1600×900 hoặc 800×450, URL `http://127.0.0.1:7777/overlay?skin=default`.
Trang đã trong suốt (`html,body{background:transparent}`), không cần CSS riêng.

## File

| File | Việc |
|---|---|
| `index.html` | khung trang, canvas 1600×900, nạp 3 script bằng đường dẫn tuyệt đối |
| `overlay.js` | tải skin, SSE, vẽ jog/knob/fader/mặt/chân, debug, tự reconnect |
| `paw.js` | máy trạng thái chân + bảng map control → bên/pose (thuần, dùng chung với Node) |
| `assets.js` | danh sách asset của skin (renderer preload và test cùng dùng) |
| `overlay.css` | nền trong suốt, canvas co giữ tỉ lệ |
| `_test/logic_test.js` | test máy trạng thái chân |
| `_test/asset_check.js` | quét `/overlay`, fetch mọi URL asset, kiểm tra 200 |

## Tham số URL

| Tham số | Việc |
|---|---|
| `?skin=default` | thư mục skin trong `skins/` (chỉ `[A-Za-z0-9_-]`) |
| `?src=/events` | đổi nguồn SSE (nhận URL tuyệt đối) |
| `?debug=1` | panel góc trái: SSE/device/FPS/pose từng chân/event cuối; khung đỏ jog/knob/fader |
| `?bg=%23rrggbb` | nền để xem thử; mặc định trong suốt (dùng `%23` cho dấu `#`) |

Mọi asset dùng đường dẫn tuyệt đối (`/web/overlay/...`, `/skins/...`) vì trang nằm ở `/overlay`.

## Hợp đồng vẽ

- Canvas nội bộ 1600×900, co theo cửa sổ, giữ tỉ lệ (letterbox trong suốt).
- Thứ tự layer lấy từ `skin.json`: `deck_base` → `@moving` → `@face` → `@paws`
  (mặc định cũng đúng thứ tự này).
- Jog: `translate(cx,cy) → rotate(rot) → scale(rx/200, ry/200) → rotate(angle) → jog_platter`.
  Mỗi event `jog_N` rel: `angle += v * 0.06`; thêm quán tính nhẹ sau khi event ngừng.
- Knob EQ: `angle = (v − 0.5) × 270°`, cùng kiểu ép elip với jog (`rx`,`ry` trong skin).
  Giá trị đầu 0.5, lấy snapshot nếu có.
- Fader: lerp `from → to` theo giá trị; `vol_1 → R`, `vol_2 → L`, `xfader → x`;
  mặc định vol = 1, xfader = 0.5. Cap xoay theo hướng rãnh.
- Mặt: `idle` mặc định; `blink` 120 ms ngẫu nhiên 2.5–6 s; `hype` khi scratch hoặc 1.5 s
  sau `fx_on`; `vibe` khi có `play_N` trong 30 s và không chạm control nào > 3 s.
- Thiếu ảnh chân: `scratch_* → jog → up`; nếu `skin.mirrorPaws` thì lật gương từ bên kia.

## Logic chân (`paw.js`)

- Deck/kênh 1 → chân R, deck/kênh 2 → chân L (`deckOnScreen` / `channelOnScreen`).
- `xfader`, `hp_mix` → chân rảnh; cả hai bận → chân thao tác gần nhất. Không có chân nào
  từng thao tác → R (quy ước để test ổn định).
- `fx_*`, `browse*`, `load_*` → chân R.
- `jog_touch` → `jog`; có delta `jog_N` thì `scratch_a` (v > 0) / `scratch_b` (v < 0).
- `jog_N` không chạm, `jog_edge_N` → `jog`.
- `eq_hi/mid/low`, `trim`, `filter` → `knob_a/knob_b`, đổi frame khi |Δv| > 0.02.
  Pose vẽ tại MID; `eq_hi` dùng offset `hi`, `eq_low`/`trim`/`filter` dùng offset `low`.
- `vol_N` → `fader`, `xfader` → `xfader`; các nút/pad/tempo/load/fx/browse → `jog`
  (bảng `CONTROL_TABLE` ở đầu `paw.js` để sau này thêm pose).
- Giữ: nút/touch đến khi nhả (tối thiểu 80 ms); abs/rel 250 ms sau event cuối.
  Ưu tiên: jog touch > nút đang giữ > abs/rel vừa động.

## Test

```bash
node --check web/overlay/overlay.js
node --check web/overlay/paw.js
node --check web/overlay/assets.js
node web/overlay/_test/logic_test.js
node web/overlay/_test/asset_check.js --base http://127.0.0.1:7788
```

`logic_test.js` chạy 67 assert (scratch R, EQ hi L kèm offset, xfader chân rảnh,
xfader hết 250 ms, ưu tiên jog touch, map control, reset). `asset_check.js` phải in
`RESULT: PASS` và liệt kê đủ 25 ảnh skin + JS/CSS/skin.json.

## Ghi chú

- `rot` trong `skin.json` tính bằng **độ** (canvas đổi sang radian khi vẽ). Hiện skin
  `default` để 0 vì độ nghiêng đã nằm trong toạ độ.
- `paw_*_xfader` là ảnh tĩnh giữa crossfader; cap crossfader vẫn chạy theo giá trị.
  Hợp đồng chưa có offset theo giá trị cho pose này.
- Nút bị mất event nhả sẽ tự nhả sau 60 s (an toàn khi rút thiết bị/restart helper).
- Chưa làm `?edit=1` (kéo thả toạ độ) và `?scale=` của `PLAN.md` §7; WP2 brief này chỉ
  chốt `skin/src/debug/bg`. Toạ độ hiện sửa trực tiếp trong `skin.json`.
- Chưa có layer đầu riêng nên bỏ qua lắc đầu (đúng phạm vi WP2).
