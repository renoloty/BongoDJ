'use strict';

/*
 * /setup in English (the source text) and Vietnamese.
 * Both columns must be unique: switching language walks the page and swaps
 * every text node or attribute found in the other column. {x} is filled by t().
 */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.BongoI18n = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  const PAIRS = [
    ["BongoDJ cat overlay for OBS, played by your Pioneer DDJ-FLX4.", "Overlay OBS mèo Bongo DJ trên bàn Pioneer DDJ-FLX4."],
    ["Status", "Trạng thái"],
    ["Connecting…", "Đang kết nối…"],
    ["DJ deck", "Bàn DJ"],
    ["No deck connected", "Chưa cắm bàn"],
    ["Overlay preview", "Xem trước overlay"],
    ["The cat follows your real deck, in the same frame OBS gets.", "Mèo cử động theo bàn thật — đúng khung OBS sẽ nhận."],
    ["BongoDJ overlay preview", "Xem trước overlay BongoDJ"],
    ["Preview background", "Nền xem thử"],
    ["Dark", "Tối"],
    ["Light", "Sáng"],
    ["Checker", "Ô caro"],
    ["Only changes the backdrop here, nothing is sent to the app.", "Chỉ đổi nền phía sau iframe, không gửi lên app."],
    ["Settings", "Cài đặt"],
    ["Changes show in the overlay right away, no refresh needed.", "Đổi là overlay cập nhật ngay, không cần Refresh."],
    ["White background", "Nền trắng"],
    ["For dark stream scenes, so the cat's outlines stand out.", "Dùng khi cảnh stream tối, để nét vẽ mèo nổi rõ."],
    ["White background style", "Kiểu nền trắng"],
    ["Transparent", "Trong suốt"],
    ["Off", "Tắt"],
    ["Cat", "Mèo"],
    ["Nods gently as it breathes, or to the music from rekordbox.", "Gật gù nhẹ theo hơi thở, hoặc theo nhạc rekordbox."],
    ["Character", "Nhân vật"],
    ["Choose who sits behind the deck.", "Chọn ai ngồi sau bàn DJ."],
    ["Choose a character", "Chọn nhân vật"],
    ["Image missing", "Thiếu ảnh"],
    ["Head bob style", "Kiểu gật gù"],
    ["Idle", "Bình thường"],
    ["To the music", "Theo nhạc"],
    ["Idle bob", "Gật bình thường"],
    ["Back to 100%", "Về 100%"],
    ["Set idle bob back to 100%", "Đặt gật bình thường về 100%"],
    ["Music sensitivity", "Độ nhạy theo nhạc"],
    ["Set music sensitivity back to 100%", "Đặt độ nhạy theo nhạc về 100%"],
    ["Soft", "Nhẹ"],
    ["Strong", "Mạnh"],
    ["Audio source for beat detection", "Nguồn âm thanh cho bộ dò nhịp"],
    ["Automatic (DDJ-FLX4)", "Tự động (DDJ-FLX4)"],
    ["Does rekordbox use ASIO4ALL? Loopback stays silent then. Pick a microphone, or a virtual cable (VB-Cable) added to ASIO4ALL.", "rekordbox dùng ASIO4ALL? Loopback sẽ im lặng. Chọn micro hoặc cáp ảo (VB-Cable) gộp vào ASIO4ALL."],
    ["Looking for devices…", "Đang tìm thiết bị…"],
    ["Loopback level", "Mức âm loopback"],
    ["No music heard, check the rekordbox output device", "Không nghe thấy nhạc, kiểm tra thiết bị phát của rekordbox"],
    ["No signal. Check microphone access in Windows Settings > Privacy > Microphone", "Không có tín hiệu. Kiểm tra quyền micro trong Windows Settings > Privacy > Microphone"],
    ["Add to OBS", "Thêm vào OBS"],
    ["Use this URL for the Browser Source.", "Dùng URL này cho Browser Source."],
    ["Overlay URL for OBS", "URL overlay cho OBS"],
    ["Copy", "Sao chép"],
    [", already transparent.", ", nền trong suốt sẵn."],
    ["In OBS, choose", "Trong OBS, chọn"],
    ["Paste the copied URL and set", "Dán URL vừa chép, đặt"],
    ["Click", "Bấm"],
    [". The overlay reconnects by itself when the app starts.", ". Overlay tự kết nối lại khi mở app."],
    ["Want to pin a style for one source? Add", "Muốn ghim kiểu cho riêng một source? Thêm"],
    ["or", "hoặc"],
    ["to the URL.", "vào URL."],
    ["MIDI diagnostics", "Chẩn đoán MIDI"],
    ["Control table, event log, FPS and SSE connection. Open it to check the deck.", "Bảng control, log event, FPS và kết nối SSE — mở khi cần kiểm tra bàn."],
    ["Open", "Mở"],
    ["Collapse", "Thu gọn"],
    ["Figures", "Thông số"],
    ["Legend", "Chú giải"],
    ["0..1: filled bar + percent", "0..1 — thanh đầy + phần trăm"],
    [": lit when the value is 1", "— sáng khi giá trị = 1"],
    [": sum of ticks, flashes on change", "— tổng tick, nháy khi đổi"],
    [": latest mode + shift", "— mode gần nhất + shift"],
    ["Controls in the contract", "Control trong contract"],
    ["Controls in the snapshot", "Control trong snapshot"],
    ["Unknown IDs", "ID lạ"],
    ["SSE reconnects", "Kết nối lại SSE"],
    ["Event log", "Log event"],
    ["Stop adding lines to the log; the control table keeps updating", "Dừng thêm dòng vào log; bảng control vẫn cập nhật"],
    ["Pause", "Tạm dừng"],
    ["Clear", "Xóa"],
    ["Waiting for", "Đang chờ"],
    ["last event: —", "event cuối: —"],
    ["EventSource, same origin", "EventSource cùng origin"],
    ["Language", "Ngôn ngữ"],
    ["Channel", "Kênh"],
    ["FX · Browse", "FX · Duyệt"],
    ["Browse", "Duyệt"],
    ["Resume", "Tiếp tục"],
    ["{n} / {max} lines", "{n} / {max} dòng"],
    ["resumed · skipped {n} events while paused", "tiếp tục · bỏ qua {n} event khi tạm dừng"],
    ["Log cleared, waiting for events…", "Đã xóa log — đang chờ event…"],
    ["Disconnected", "Mất kết nối"],
    ["{name} connected", "{name} đã kết nối"],
    ["Could not save the bob strength, please try again.", "Chưa lưu được độ mạnh gật — thử lại nhé."],
    ["Could not change the character, please try again.", "Chưa đổi được nhân vật — thử lại nhé."],
    ["Could not change the head bob, please try again.", "Chưa đổi được kiểu gật gù — thử lại nhé."],
    ["Could not change the audio device, please try again.", "Chưa đổi được thiết bị âm thanh — thử lại nhé."],
    ["Could not save to the app, please try again.", "Chưa lưu được lên app — thử lại nhé."],
    ["settings", "cài đặt"],
    ["changing the bob strength failed: {error}", "đổi độ mạnh gật thất bại: {error}"],
    ["changing the character failed: {error}", "đổi nhân vật thất bại: {error}"],
    ["changing the head bob failed: {error}", "đổi gật gù thất bại: {error}"],
    ["changing the device failed: {error}", "đổi thiết bị thất bại: {error}"],
    ["changing the background failed: {error}", "đổi nền thất bại: {error}"],
    ["Capturing an input device", "Đang thu thiết bị input"],
    ["Capturing loopback", "Đang thu loopback"],
    ["No audio captured yet", "Chưa thu được âm"],
    ["Audio being played (loopback)", "Âm thanh đang phát (loopback)"],
    ["Input devices (microphone, virtual cable)", "Thiết bị thu (micro, cáp ảo)"],
    ["Copied ✓", "Đã chép ✓"],
    ["URL copied to the clipboard.", "Đã chép URL vào clipboard."],
    ["Could not copy automatically. The URL is selected, press Ctrl+C.", "Không chép tự động được — URL đã được chọn, bấm Ctrl+C nhé."],
    ["last event: t={t} ms · {id}", "event cuối: t={t} ms · {id}"],
    ["settings · background={bg} · bob={head} · idle={idle}% · music={music}%", "settings · nền={bg} · gật gù={head} · thường={idle}% · nhạc={music}%"],
    ["off", "tắt"],
    ["deck", "bàn DJ"],
    ["device connected", "device đã kết nối"],
    ["device disconnected", "device chưa cắm"],
    ["EventSource error: {error}", "EventSource lỗi: {error}"],
    ["reconnected to /events", "đã kết nối lại /events"],
    ["lost /events. Is bongodj.exe or replay.js running?", "mất kết nối /events — kiểm tra bongodj.exe hoặc replay.js đã chạy chưa?"],
    ["bad JSON from /events: {error}", "JSON hỏng từ /events: {error}"],
    ["ingest error: {error}", "ingest lỗi: {error}"],
    ["no data yet", "chưa có dữ liệu"],
    ["last data {age}s ago · retries {n}", "dữ liệu cuối {age}s trước · thử lại {n}"],
  ];
  const LANGS = ['en', 'vi'];
  const ATTRS = ['title', 'aria-label', 'label'];
  const toVi = new Map(PAIRS);
  const toEn = new Map(PAIRS.map(([en, vi]) => [vi, en]));
  let lang = 'en';

  /** Text for the current language; `en` is the English source. */
  function t(en, vars) {
    const text = lang === 'vi' ? toVi.get(en) || en : en;
    return vars ? text.replace(/\{(\w+)\}/g, (all, key) => (key in vars ? String(vars[key]) : all)) : text;
  }

  function setLang(next, root) {
    lang = next;
    document.documentElement.lang = next;
    const map = next === 'vi' ? toVi : toEn;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const key = node.data.trim().replace(/\s+/g, ' ');
      if (map.has(key)) node.data = node.data.replace(node.data.trim(), () => map.get(key));
    }
    for (const attr of ATTRS) {
      for (const element of root.querySelectorAll(`[${attr}]`)) {
        const text = map.get(element.getAttribute(attr));
        if (text) element.setAttribute(attr, text);
      }
    }
  }

  return { PAIRS, LANGS, t, setLang };
});
