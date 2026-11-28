# Robot ẩn bình luận Facebook

Dịch vụ nhỏ cho Page của Tạ. Robot **chỉ ẩn** bình luận bằng Graph API chính thức, trường `is_hidden=true`. Không xóa. Không trả lời công khai. Không nhắn Messenger.

Ẩn khi luật từ khóa chắc đó là spam, xúc phạm, hoặc khiếu nại. Câu vừa xúc phạm vừa khiếu nại được ghi là khiếu nại và vẫn ẩn. So sánh giá và lệch chủ đề vẫn hiện, ghi nhật ký trạng thái đang chờ. Câu không chắc cũng đang chờ, không ẩn.

Tiếng Việt có dấu, tiếng Việt không dấu, và tiếng Anh đều vào luật. Ngôn ngữ khác chỉ vào nhật ký.

Webhook trường `feed` là đường chính. Vòng quét định kỳ chỉ đọc cửa sổ mới kể từ lần quét thành công trước, làm lưới cho comment bị webhook bỏ sót và comment trên bài quảng cáo. Một comment chỉ ẩn một lần.

## Việc robot không làm

- Không `DELETE` comment.
- Không đăng comment trả lời, không nhắn riêng.
- Không gọi Instagram, Threads, Audience Network.
- Không đọc lịch sử comment cũ hơn con trỏ lần quét đầu.
- Không quét ad account khi chưa có từng id `act_…`.
- Không ghi token vào nhật ký hay vào git.

Thiếu `PAGE_ACCESS_TOKEN`, hoặc đặt `DRY_RUN=1`, thì chương trình vẫn chạy nhưng **không gọi Meta**. Mọi lệnh ẩn được ghi `api_result` là `dry_run`.

## Cài Rust

Cần Rust stable trên máy chủ Linux hoặc trên macOS. File `rust-toolchain.toml` trỏ kênh stable, nên `cargo test` dùng toolchain đó khi máy có rustup.

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustc --version
```

## Cấu hình

Tạo file môi trường **ngoài repo**, ví dụ `/etc/fbpage.env` trên Linux. Đặt quyền `chmod 600`. Không commit file này.

```bash
PAGE_ID=1234567890
PAGE_ACCESS_TOKEN=
VERIFY_TOKEN=mot-chuoi-bi-mat
APP_SECRET=
# AD_ACCOUNT_IDS=act_111,act_222
# GRAPH_API_VERSION=v26.0
# BIND_ADDR=0.0.0.0:8080
# KEYWORDS_PATH=/opt/fbpage/keywords.json
# LOG_PATH=/var/lib/fbpage/comments.jsonl
# STATE_PATH=/var/lib/fbpage/state.json
# SCAN_INTERVAL_SECS=21600
# ASSIGNEE=ten-nguoi-truc
# DRY_RUN=1
```

| Biến | Bắt buộc để chạy thật | Ý nghĩa |
| --- | --- | --- |
| `PAGE_ID` | Có | Page cần trông |
| `PAGE_ACCESS_TOKEN` | Có | Page access token. Thiếu thì dry-run |
| `VERIFY_TOKEN` | Có, nếu bật webhook | Khớp `hub.verify_token` |
| `APP_SECRET` | Có, nếu bật webhook | Kiểm tra `X-Hub-Signature-256` |
| `AD_ACCOUNT_IDS` | Không | Các id `act_…`, cách nhau bởi dấu phẩy. Trống thì không quét ads |
| `GRAPH_API_VERSION` | Không | Mặc định `v26.0`. Đối chiếu dashboard trước khi chạy thật |
| `BIND_ADDR` | Không | Mặc định `0.0.0.0:8080` |
| `KEYWORDS_PATH` | Không | Mặc định `keywords.json` |
| `LOG_PATH` | Không | Mặc định `logs/comments.jsonl` |
| `STATE_PATH` | Không | Con trỏ quét và comment đã xử lý |
| `SCAN_INTERVAL_SECS` | Không | Mặc định 21600 giây (6 giờ), tối thiểu 60 |
| `ASSIGNEE` | Không | Người nhận, ghi vào mỗi dòng khiếu nại và các dòng khác |
| `DRY_RUN` | Không | `1` thì không gọi Meta dù đã có token |

Quyền app Meta khi chạy thật: `pages_show_list`, `pages_read_user_content`, `pages_read_engagement`, `pages_manage_engagement`, `pages_manage_metadata`. Thêm `ads_read` chỉ khi đã có `act_` và cần đọc `effective_object_story_id`. Không xin `pages_messaging`. Không xin quyền Instagram.

Token để trên máy chủ. Không dán vào chat hay bảng tính.

## Từ khóa

`keywords.json` là danh sách mẫu, chưa ký. Sửa cho đúng Page rồi mới tắt dry-run. Máy tự khớp bản có dấu và không dấu. Cụm từ khớp theo từ, không nuốt từ dài hơn (ví dụ `ngu` không khớp `người`).

Ngoài file, robot coi là spam nếu thấy số điện thoại Việt Nam hoặc link không thuộc Facebook.

Luật:

- Khiếu nại thắng xúc phạm: vẫn ẩn, loại là `complaint`.
- So sánh giá, hoặc lệch chủ đề, mà đồng thời khớp một luật ẩn: không chắc, không ẩn.
- Số điện thoại hoặc link lạ vẫn ẩn dù câu có chữ so giá.
- Chỉ có tên đối thủ, chưa có mẫu tấn công: không ẩn.
- Tên đối thủ kèm mẫu tấn công trong file: ẩn.
- `verb` `remove`, `hide`, `unhide`: chỉ ghi log.
- Mention và đánh giá: chỉ ghi log, không ẩn.
- Bài không thuộc Page này: chỉ ghi log, không ẩn.

## Chạy trên Linux

```bash
cd /opt/fbpage
cargo build --release
sudo install -m 0755 target/release/fbpage /usr/local/bin/fbpage
sudo mkdir -p /var/lib/fbpage
sudo chown fbpage:fbpage /var/lib/fbpage
```

Tạo user hệ thống `fbpage` nếu chưa có. File `/etc/fbpage.env` thuộc user đó.

`/etc/systemd/system/fbpage.service`:

```ini
[Unit]
Description=Facebook comment hide robot
After=network-online.target

[Service]
User=fbpage
EnvironmentFile=/etc/fbpage.env
ExecStart=/usr/local/bin/fbpage
Restart=on-failure
WorkingDirectory=/opt/fbpage

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now fbpage
sudo systemctl status fbpage
```

Webhook cần HTTPS công khai trỏ tới `http://127.0.0.1:8080/webhook` (nginx hoặc Caddy đứng trước).

## Chạy trên macOS

Máy dev hoặc một Mac luôn mở:

```bash
cd /duong/dan/fbpage
cargo build --release
sudo install -m 0755 target/release/fbpage /usr/local/bin/fbpage
```

Bọc biến môi trường, không nhét token vào plist rồi commit:

```bash
#!/bin/sh
set -a
. /usr/local/etc/fbpage.env
set +a
exec /usr/local/bin/fbpage
```

Lưu thành `/usr/local/bin/fbpage-run`, `chmod 755`. File env: `chmod 600 /usr/local/etc/fbpage.env`.

`~/Library/LaunchAgents/com.fbpage.robot.plist` (chỉ nằm trên máy, không đưa vào git):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.fbpage.robot</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/local/bin/fbpage-run</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
</dict>
</plist>
```

```bash
launchctl load ~/Library/LaunchAgents/com.fbpage.robot.plist
```

Muốn chạy tay trong terminal: `set -a; source /usr/local/etc/fbpage.env; set +a; cargo run --release`.

## Dry-run và webhook tại máy

Không cần token:

```bash
cargo test
BIND_ADDR=127.0.0.1:8080 PAGE_ID=1 VERIFY_TOKEN=abc APP_SECRET=def cargo run
```

Dòng stderr có `dry-run` nghĩa là chưa gọi Meta.

Kiểm tra challenge:

```bash
curl "http://127.0.0.1:8080/webhook?hub.mode=subscribe&hub.verify_token=abc&hub.challenge=12345"
```

Kết quả là `12345`.

Thử một comment giả, chữ ký HMAC:

```bash
BODY='{"object":"page","entry":[{"id":"1","changes":[{"field":"feed","value":{"item":"comment","verb":"add","comment_id":"1_2","post_id":"1_9","message":"hàng lỗi"}}]}]}'
SIG=$(printf '%s' "$BODY" | openssl dgst -sha256 -hmac "def" | awk '{print $2}')
curl -s -o /dev/null -w "%{http_code}\n" -X POST http://127.0.0.1:8080/webhook \
  -H "Content-Type: application/json" \
  -H "X-Hub-Signature-256: sha256=$SIG" \
  -d "$BODY"
```

Xem `logs/comments.jsonl`. Dòng khiếu nại có `status` là `hidden` và `api_result` là `dry_run`. Trên Facebook comment vẫn hiện, vì dry-run không gọi API.

Sức khỏe tiến trình: `curl -s http://127.0.0.1:8080/health` trả `ok`.

## Webhook trên Meta

1. App loại Business, đúng Business Manager của Page.
2. Callback URL: `https://ten-mien/webhook`.
3. Verify token trùng `VERIFY_TOKEN`.
4. Đăng ký Page vào trường `feed`. Người cấp quyền cần nhiệm vụ MODERATE và quyền `pages_manage_metadata`.
5. `APP_SECRET` của app điền vào môi trường. Robot từ chối POST nếu chữ ký sai.

`GET` trả `hub.challenge` khi token đúng. `POST` kiểm tra `X-Hub-Signature-256` trên đúng phần thân request, trả lời ngay, rồi phân loại. `item=comment` với `verb` `add` hoặc `edited` thì phân loại lại. Comment đã ẩn mà tác giả sửa: ghi nội dung mới, giữ ẩn, không gọi API lần nữa.

## Quét

Lần chạy đầu ghi con trỏ bằng thời điểm hiện tại. Không kéo lịch sử. Mỗi vòng lấy feed Page với `since` bằng con trỏ, rồi comment của từng bài với `filter=stream`. Con trỏ chỉ nhích sau lần đọc thành công.

Có `AD_ACCOUNT_IDS` thì đọc ad đang chạy, lấy `creative.effective_object_story_id`, rồi comment của bài đó. Nhiều ad trỏ một bài thì chỉ đọc một lần. Không có `act_` thì bỏ bước này. Webhook vẫn nhận comment ads mà Meta gửi tới.

Lỗi mã 190: dừng ẩn và quét trong tiến trình này, ghi một dòng để người trực Page xử lý trong ngày. Lỗi giới hạn gọi: giãn lịch, tối đa 24 giờ, không bắn lại ngay. Lỗi quyền trên một bài: ghi không kiểm được một lần, không thử mãi bài đó.

## Nhật ký

Mỗi dòng là một object JSON. `ts` là giờ UTC.

| Trường | Ý nghĩa |
| --- | --- |
| `page_id`, `post_id`, `comment_id` | Id Meta |
| `ad_id` | Ad nếu map được, không thì `null` |
| `category` | `spam`, `insult`, `complaint`, `competitor_attack`, `price_comparison`, `off_topic`, `competitor_unclear`, `other_language`, `unmatched`, `uncertain`, `mention`, `rating`, `lifecycle`, `out_of_scope`, `unreadable`, `token` |
| `confidence` | `sure` hoặc `unsure` |
| `action` | `hide`, `keep_hidden`, `log_only`, `pause` |
| `status` | `hidden` đã ẩn, `waiting` đang chờ và vẫn hiện, `unchecked` không kiểm được, `logged` sự kiện vòng đời |
| `api_result` | `ok`, `dry_run`, `error`, `rate_limited`, `token_error`, `token_paused`, `not_called`, `skipped` |
| `comment_link` | `https://www.facebook.com/{comment_id}` |
| `assignee` | Người nhận |
| `editor` | Tên người sửa nếu `verb` là `edited` |
| `message` | Nguyên văn, cắt ở 4000 ký tự |
| `source` | `webhook` hoặc `scan` |

Khiếu nại đã ẩn vẫn nằm trong file này để người nhận xử lý trong ngày trên Meta Business Suite. So giá và lệch chủ đề có `status` là `waiting` và không có lệnh ẩn.

Giữ nguyên văn đúng số ngày Operations chốt, rồi lưu file và bỏ phần `message` nếu không còn cần đối soát. File log và file state không chứa token.

## Kiểm thử

```bash
cargo test
```

Bộ test không gọi Meta. Thiếu token thì binary in `dry-run` và vẫn nghe cổng.

## Gọi API khi đã tắt dry-run

Chỉ một kiểu ghi: `POST /{version}/{comment-id}` với `is_hidden=true`. Đọc comment dùng `GET` và `filter=stream`. Không có lệnh xóa, không có lệnh đăng trả lời.
