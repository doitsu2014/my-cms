# Đặc tả nghiệp vụ: Sao lưu và khôi phục My-CMS

## 1. Tổng quan

### 1.1 Mục tiêu

Cho phép quản trị viên sao lưu dữ liệu của một instance My-CMS/Supabase thành một tệp ZIP có thể tải xuống, sau đó tải ZIP lên từ giao diện admin để khôi phục vào một instance đích được cấu hình sẵn.

Feature phải hỗ trợ chọn instance nguồn khi sao lưu và chọn instance đích khi khôi phục. Cả thao tác tạo backup và upload/import để restore đều phải thực hiện được từ UI admin.

### 1.2 Đối tượng sử dụng

- **Quản trị viên hệ thống:** chọn instance, tạo/tải backup, tải ZIP lên, xem kết quả kiểm tra và xác nhận restore.
- **Người vận hành:** theo dõi tiến trình, xử lý lỗi và thực hiện quy trình khôi phục khi có sự cố.
- **Người dùng CMS:** đối tượng được bảo vệ dữ liệu; không trực tiếp thao tác feature này.

### 1.3 Thuật ngữ

| Thuật ngữ | Ý nghĩa |
| --- | --- |
| Instance | Một môi trường My-CMS/Supabase đã được cấu hình và được phép chọn trong admin, ví dụ staging hoặc production. |
| Backup package | Tệp ZIP chứa dữ liệu backup, thông tin kiểm tra tính toàn vẹn và hướng dẫn/công cụ restore tương thích. |
| Restore | Khôi phục dữ liệu từ backup package vào instance đích. |
| Preflight | Bước kiểm tra package, khả năng tương thích, phạm vi dữ liệu và tác động lên instance đích trước khi restore. |

## 2. Phạm vi nghiệp vụ

### 2.1 Dữ liệu cần sao lưu

Một backup hoàn chỉnh phải bao gồm các nhóm dữ liệu thuộc phạm vi được phê duyệt cho instance:

1. **Database:** dữ liệu My-CMS trong PostgreSQL, gồm các schema/bảng và quan hệ thuộc hệ thống.
2. **GoTrue/Auth:** người dùng và dữ liệu định danh cần thiết để khôi phục tài khoản theo phương thức được Supabase hỗ trợ.
3. **Storage:** toàn bộ object/blob bytes thuộc các bucket trong phạm vi backup, cùng bucket, đường dẫn và metadata cần thiết để nhận diện object.
4. **Thông tin gói backup:** manifest, phiên bản định dạng, danh mục thành phần, dung lượng và checksum.
5. **Restore:** hướng dẫn và restore command/tool tương thích với định dạng package.

Không được tuyên bố package bao gồm dữ liệu hoặc cấu hình mà quy trình thực tế không thể xuất và khôi phục. Khả năng xuất/khôi phục GoTrue, schema do Supabase quản lý, cấu hình Auth và các thành phần nền tảng phải được xác minh theo phiên bản và mô hình hosting được hỗ trợ.

### 2.2 Ngoài phạm vi mặc định

Trừ khi được bổ sung và phê duyệt riêng, package không bao gồm project settings, secrets, cấu hình nhà cung cấp đăng nhập, edge functions, cấu hình triển khai hoặc các thiết lập Supabase không nằm trong dữ liệu database/Storage đã thống nhất.

### 2.3 Quy tắc khôi phục mặc định

Restore thay thế dữ liệu thuộc phạm vi đã chọn trên instance đích; không phải thao tác merge. Trước khi chạy, admin phải thấy rõ instance đích và tác động thay thế, sau đó xác nhận riêng. Không được thay đổi dữ liệu đích trong bước upload hoặc preflight.

## 3. Sơ đồ quy trình người dùng

```mermaid
flowchart TD
    A[Admin mở Backup & Restore] --> B{Chọn thao tác}
    B -->|Tạo backup| C[Chọn instance nguồn]
    C --> D[Yêu cầu tạo backup]
    D --> E[Hệ thống thu thập database, Auth và Storage]
    E --> F{Đủ thành phần và kiểm tra hợp lệ?}
    F -->|Không| G[Đánh dấu thất bại, hiển thị lỗi an toàn]
    F -->|Có| H[Đóng gói ZIP và xác minh checksum]
    H --> I[Admin tải ZIP đã xác minh]
    B -->|Khôi phục| J[Chọn instance đích và tải ZIP lên]
    J --> K[Preflight: kiểm tra package và tương thích]
    K --> L{Preflight đạt?}
    L -->|Không| M[Từ chối restore, không thay đổi dữ liệu đích]
    L -->|Có| N[Hiển thị nguồn, đích và tác động thay thế]
    N --> O{Admin xác nhận?}
    O -->|Không| P[Hủy, không thay đổi dữ liệu đích]
    O -->|Có| Q[Tạo điểm phục hồi và chạy restore]
    Q --> R{Restore và kiểm tra sau restore đạt?}
    R -->|Không| S[Rollback hoặc báo cần can thiệp]
    R -->|Có| T[Hoàn tất và ghi audit]
```

## 4. User stories và tiêu chí chấp nhận

### US-01 — Chọn instance nguồn để tạo backup

**Là** quản trị viên, **tôi muốn** chọn một instance nguồn đã được cấu hình, **để** sao lưu đúng môi trường cần bảo vệ.

**Acceptance criteria**

- **Given** tôi đã đăng nhập với quyền quản trị viên và có ít nhất một instance được phép backup, **When** tôi mở trang Backup & Restore, **Then** hệ thống hiển thị danh sách instance được phép chọn cùng nhãn môi trường dễ nhận biết.
- **Given** tôi không có quyền quản trị viên, **When** tôi truy cập trang hoặc gọi trực tiếp chức năng liệt kê instance, **Then** hệ thống từ chối và không tiết lộ danh sách instance.
- **Given** không có instance nào được cấu hình hoặc khả dụng, **When** trang được tải, **Then** hệ thống thông báo không thể tạo backup và không cho bắt đầu job.

### US-02 — Tạo và tải backup ZIP

**Là** quản trị viên, **tôi muốn** tạo backup từ UI và tải xuống một ZIP hoàn chỉnh, **để** lưu trữ hoặc dùng cho khôi phục.

**Acceptance criteria**

- **Given** tôi đã chọn instance nguồn hợp lệ, **When** tôi yêu cầu tạo backup, **Then** hệ thống tạo một job và UI hiển thị mã job cùng trạng thái.
- **Given** job đang chạy, **When** tôi xem trang trạng thái, **Then** UI hiển thị trạng thái hiện tại, thời điểm và tiến độ nếu đo được; lỗi được diễn đạt an toàn, không lộ dữ liệu nhạy cảm.
- **Given** một thành phần bắt buộc như database, Auth hoặc object Storage không thể thu thập đầy đủ, **When** job kết thúc, **Then** job được đánh dấu thất bại và package không được hiển thị như một backup có thể restore.
- **Given** mọi thành phần bắt buộc đã được thu thập và xác minh, **When** job hoàn tất, **Then** package ZIP chứa các thành phần đã thống nhất, manifest, checksum và restore command/tool hoặc hướng dẫn tương thích.
- **Given** package chưa hoàn tất hoặc checksum không hợp lệ, **When** tôi yêu cầu tải xuống, **Then** hệ thống từ chối tải package đó như một bản backup hợp lệ.
- **Given** package đã được xác minh, **When** tôi tải ZIP, **Then** hệ thống cung cấp đúng package gắn với job và instance nguồn đã chọn.

### US-03 — Tải ZIP lên và kiểm tra trước restore

**Là** quản trị viên, **tôi muốn** upload package và chạy preflight trước khi restore, **để** biết package có thể được áp dụng an toàn vào instance đích hay không.

**Acceptance criteria**

- **Given** tôi có quyền quản trị viên, **When** tôi chọn instance đích và tải ZIP từ UI admin, **Then** hệ thống tiếp nhận package trong vùng lưu trữ riêng tư và hiển thị trạng thái upload/kiểm tra.
- **Given** ZIP bị lỗi, thiếu manifest/thành phần bắt buộc, checksum sai, định dạng không được hỗ trợ hoặc package không tương thích với target, **When** preflight chạy, **Then** hệ thống từ chối package, giải thích lý do ở mức an toàn và không thay đổi dữ liệu đích.
- **Given** ZIP vượt giới hạn dung lượng/số lượng entry hoặc có đường dẫn không an toàn, **When** package được kiểm tra, **Then** hệ thống từ chối package trước khi thực hiện restore.
- **Given** preflight thành công, **When** kết quả hiển thị, **Then** admin thấy được nguồn package, instance đích, phạm vi thành phần, khả năng tương thích, tác động thay thế và cảnh báo liên quan.

### US-04 — Xác nhận và thực hiện restore

**Là** quản trị viên, **tôi muốn** xác nhận rõ instance đích trước khi restore, **để** tránh ghi đè nhầm môi trường.

**Acceptance criteria**

- **Given** preflight đã thành công, **When** hệ thống yêu cầu xác nhận, **Then** màn hình nêu rõ tên/môi trường instance đích, package được dùng và dữ liệu nào sẽ bị thay thế.
- **Given** tôi chưa xác nhận hoặc hủy thao tác, **When** tôi rời bước xác nhận, **Then** restore không chạy và dữ liệu đích không bị thay đổi.
- **Given** tôi xác nhận restore, **When** hệ thống bắt đầu công việc, **Then** hệ thống ghi nhận job/audit và tạo hoặc xác nhận có điểm phục hồi đủ để xử lý lỗi trước khi thay đổi dữ liệu đích.
- **Given** restore hoàn tất, **When** kiểm tra sau restore thành công, **Then** job được đánh dấu thành công và kết quả kiểm tra được ghi nhận.
- **Given** một thành phần restore hoặc kiểm tra sau restore thất bại, **When** job kết thúc, **Then** hệ thống không báo thành công; hệ thống rollback hoặc hiển thị rõ trạng thái cần khôi phục/can thiệp thủ công.

### US-05 — Ngăn truy cập và thao tác trái phép

**Là** chủ sở hữu hệ thống, **tôi muốn** các thao tác backup/restore chỉ dành cho quản trị viên được cấp quyền, **để** bảo vệ dữ liệu và bí mật của các instance.

**Acceptance criteria**

- **Given** người dùng không có quyền quản trị viên, **When** họ gọi trực tiếp bất kỳ chức năng liệt kê instance, tạo job, upload, preflight, download hoặc restore nào, **Then** hệ thống từ chối ở phía server.
- **Given** người dùng không được phép truy cập một job/package, **When** họ đoán hoặc sử dụng ID của job/package đó, **Then** hệ thống không trả dữ liệu hay tệp của tài nguyên đó.
- **Given** backup hoặc restore được thực hiện, **When** audit được ghi, **Then** audit ghi actor, instance nguồn/đích, package/job, thời điểm và kết quả nhưng không ghi credentials, token, mật khẩu hay nội dung object/database.
- **Given** package được tạo hoặc upload, **When** dữ liệu được truyền hoặc lưu tạm/lưu trữ, **Then** dữ liệu được bảo vệ theo chính sách mã hóa và quyền truy cập đã phê duyệt.

### US-06 — Theo dõi kết quả và xử lý lỗi

**Là** quản trị viên hoặc người vận hành, **tôi muốn** xem trạng thái cuối cùng và hướng xử lý khi job thất bại, **để** biết dữ liệu đang an toàn hay cần can thiệp.

**Acceptance criteria**

- **Given** backup hoặc restore đang chạy, **When** tôi xem job, **Then** hệ thống hiển thị trạng thái và mã tham chiếu có thể dùng để tra cứu.
- **Given** job thất bại, **When** kết quả được hiển thị, **Then** thông báo nêu thành phần/bước thất bại ở mức an toàn và trạng thái rollback hoặc yêu cầu can thiệp.
- **Given** job đã kết thúc, **When** người có quyền xem audit, **Then** họ có thể xác định ai thực hiện, instance liên quan, thời điểm, kết quả và package/job tương ứng.

## 5. Quy tắc nghiệp vụ

| ID | Quy tắc |
| --- | --- |
| BR-01 | Chỉ instance được cấu hình phía server và được phép theo quyền người dùng mới xuất hiện trong UI. |
| BR-02 | Thông tin kết nối, database credentials, service-role key và endpoint tùy ý không được gửi từ browser để lựa chọn instance. |
| BR-03 | Một backup chỉ được coi là hoàn tất khi mọi thành phần bắt buộc đã được thu thập, đóng gói và xác minh theo tiêu chuẩn đã công bố. |
| BR-04 | Restore mặc định thay thế dữ liệu thuộc phạm vi được hỗ trợ trên instance đích; không âm thầm merge. |
| BR-05 | Upload và preflight không được thay đổi dữ liệu instance đích. Chỉ job restore sau xác nhận tường minh mới được phép thay đổi dữ liệu. |
| BR-06 | Không thực thi script hoặc command do ZIP tải lên cung cấp. Restore phải dùng công cụ đã được hệ thống phê duyệt và hỗ trợ phiên bản package đó. |
| BR-07 | Khi restore lỗi, hệ thống phải rollback hoặc báo trạng thái recovery-required; không được báo thành công một phần. |
| BR-08 | Chặn job restore đồng thời có khả năng xung đột trên cùng target; tránh tạo job trùng do submit lặp. |
| BR-09 | Package backup chứa dữ liệu nhạy cảm, không chứa credentials/secrets và phải tuân thủ chính sách lưu trữ, mã hóa, retention và xóa đã được phê duyệt. |

## 6. Yêu cầu phi chức năng và kiểm soát

- **Bảo mật:** phân quyền server-side cho mọi thao tác; bảo vệ dữ liệu truyền và lưu; che giấu thông tin nhạy cảm trong log, lỗi, audit và metric.
- **An toàn ZIP:** từ chối path traversal, đường dẫn tuyệt đối, symlink, entry trùng/xung đột, archive bomb, file quá lớn và package vượt giới hạn cấu hình.
- **Tính toàn vẹn:** kiểm tra checksum trước khi restore và xác minh dữ liệu sau restore theo phạm vi đã định nghĩa.
- **Tính nhất quán:** công bố phương thức và giới hạn nhất quán của backup. Không gọi là point-in-time nếu chưa chứng minh được sự nhất quán giữa database, Auth và object storage.
- **Khả năng phục hồi:** có quy trình rollback/khôi phục, giới hạn thời gian lưu bản tạm và bài kiểm tra restore định kỳ trước khi bật production.
- **Vận hành:** ghi nhận thời lượng, số byte/object, kết quả theo thành phần và thời gian phục hồi; metric không chứa thông tin định danh cá nhân hoặc bí mật.

## 7. Điều kiện phát hành

Không bật restore cho production trước khi các điều kiện sau được xác minh và phê duyệt:

1. Phạm vi schema/bảng và phương thức khôi phục GoTrue/Auth được xác nhận cho phiên bản Supabase hỗ trợ.
2. Phương thức lấy/khôi phục object Storage, bucket metadata và liên kết dữ liệu được kiểm chứng.
3. Mức nhất quán được công bố; giới hạn và ảnh hưởng lên session người dùng được nêu rõ.
4. Có mã hóa và quản lý khóa, giới hạn upload/package, chính sách retention/xóa.
5. Quy trình tạo điểm phục hồi, rollback và xử lý restore thất bại đã được kiểm thử.
6. Restore drill thành công trên môi trường đại diện; có tiêu chí thời gian phục hồi và mức mất dữ liệu chấp nhận được.
7. Với production, quyền xác nhận bổ sung/second-person approval được quyết định và áp dụng nếu chính sách yêu cầu.

## 8. Giả định và câu hỏi cần BA/Product xác nhận

1. Những môi trường Supabase nào được hỗ trợ: self-hosted, Supabase hosted hay cả hai? Phiên bản nào?
2. “Toàn bộ dữ liệu Supabase” có nghĩa là dữ liệu My-CMS cùng GoTrue và Storage, hay bao gồm cả schema/dữ liệu hệ thống do Supabase quản lý? Cần chốt danh sách bao gồm/loại trừ.
3. Có yêu cầu giữ password hash để user đăng nhập bằng mật khẩu cũ sau restore không? Phương thức khôi phục được nền tảng hỗ trợ là gì?
4. Tạo backup có được phép tạm dừng ghi dữ liệu không? Nếu không, mức độ nhất quán chấp nhận được là gì?
5. Instance đích có thể khác instance nguồn không? Có cần ánh xạ ID, URL, domain hoặc bucket giữa hai môi trường không?
6. Giới hạn dung lượng ZIP, thời gian giữ backup và nơi lưu package là gì?
7. Ai được restore vào production? Có cần người thứ hai phê duyệt không?
8. Mục tiêu RPO/RTO cần đạt là bao nhiêu và tần suất restore drill ra sao?

## 9. Hành vi backup và restore

> Trạng thái: mô tả dưới đây theo đặc tả của intent `plan-implementing-the-backup-restore-fea` và mã trong `apps/api/domain_backup`. Các handler upload, preflight, restore, download và adapter restore đang được hoàn thiện cùng đợt; chưa có mục nào ở đây được xác minh trên một lần chạy thực tế. Các test cần Docker (`#[ignore]`) chạy cục bộ, không chạy trong CI.

**Backup thật.** `POST /backup/jobs` với `{instance_id}` tạo job `backup` (không còn synthetic). Worker đọc Database + Auth từ một snapshot `SERIALIZABLE, READ ONLY, DEFERRABLE` (`pg_export_snapshot`), chạy `pg_dump` 15 với `--snapshot` cho các schema ứng dụng và cho `auth.users`, `auth.identities`. Danh sách object Storage lấy từ chính snapshot đó; nội dung từng object được tải qua Storage API và kiểm tra kích thước, SHA-256. Object đổi hoặc biến mất trong lúc capture bị đánh dấu (`flagged_objects`) và chỉ tạo cảnh báo; Storage API v1.60.2 trả HTTP 400 kèm body `statusCode "404"` (hoặc HTTP 404) cho object đã bị xóa, và object đó được ghi với lý do `deleted_during_capture`, còn mọi lỗi 400/5xx khác làm job `failed`. Trước khi dump, hệ thống gọi thử Storage API; nếu Storage không truy cập được thì job `failed` với `STORAGE_UNAVAILABLE`, kể cả khi instance chưa có object nào. Thiếu thành phần bắt buộc thì job `failed`. Hệ thống không tạm dừng ghi; manifest ghi mức nhất quán `db-auth-snapshot; storage-listed-at-snapshot; not point-in-time`. Không backup MFA factor, session và refresh token: sau restore mọi người dùng phải đăng nhập lại và đăng ký lại MFA.

**Package.** Một file ZIP, mọi entry ở dạng Stored: `manifest.json` và `manifest.tag` (plaintext), `RESTORE.md`, `database.dump.enc`, `auth.dump.enc`, `storage/buckets.json.enc`, `storage/objects.jsonl.enc`, `storage/blobs/<index>.enc`. Mỗi thành phần được mã hóa AES-256-GCM bằng data key 256-bit sinh riêng cho package; data key được bọc bằng khóa mã hóa chung của CMS (Docker secret `cms_encryption_key`, cũng dùng để mã hóa AI provider key). Manifest chỉ chứa key id và khóa đã bọc. ZIP không chứa khóa, secret hay thông tin kết nối. Sau khi ghi, file được đọc lại để tính SHA-256 và xác minh từng entry. Package được mở bằng khóa có key id ghi trong manifest: khóa chung, hoặc khóa cũ được khai báo chỉ để đọc. Package cũ không được mã hóa lại. Key id chưa được nạp bị từ chối ở preflight (`UNKNOWN_KEY_ID`); cùng key id nhưng nội dung khóa khác thì bị từ chối với `CHECKSUM_MISMATCH`.

**Bước của job.** Job ghi `step` hiện tại hoặc bước lỗi: `capture`, `package`, `recovery_point`, `db_apply`, `storage_apply`, `verify`, `rollback`. Mỗi bước có ngân sách thời gian riêng `BACKUP_JOB_DEADLINE_SECS`.

**Download.** `GET /backup/jobs/{id}/download` stream ZIP chỉ khi job backup `succeeded`, package chưa hết hạn và SHA-256 của file còn khớp giá trị đã lưu. Mọi trường hợp khác bị từ chối và không trả byte (`DOWNLOAD_DENIED`, `PACKAGE_EXPIRED`, `CHECKSUM_MISMATCH`); job hoặc package không tồn tại hay không thuộc instance được phép trả cùng một 404. Download thành công ghi audit `download.granted`.

**Upload.** UI admin gửi package theo từng phần 8 MiB, lần lượt từng phần một, nên mỗi request nhỏ hơn giới hạn 100 MB của proxy. Nguyên nhân lỗi upload trên site thật vẫn là **chưa xác minh** (unverified); cách ghi bằng chứng trước khi triển khai API mới nằm trong [README của docker-swarm](../../deployments/docker-swarm/README.md#record-why-uploads-fail-before-the-new-api).

| Request | Kết quả |
| --- | --- |
| `POST /backup/uploads` với `{target_instance_id, bytes}` | 201 `{upload: {id, target_instance_id, bytes, received_bytes, part_size, expires_at}}`; giữ chỗ đúng `bytes` |
| `PUT /backup/uploads/{id}/parts/{n}?sha256=<hex>`, body `application/octet-stream` | 200 `{upload}`; phần được đánh số từ 0 |
| `GET /backup/uploads/{id}` | 200 `{upload}`, dùng để tiếp tục |
| `POST /backup/uploads/{id}/complete` | 201 `{package}`; gọi lại sau khi thành công trả 200 với cùng package |
| `DELETE /backup/uploads/{id}` | 204; file và chỗ đã giữ được giải phóng ngay |

Các mã từ chối:

| Trường hợp | Trả lời |
| --- | --- |
| `bytes` thiếu, âm hoặc không phải số; số phần hoặc `sha256` sai dạng; body của một phần bị cắt | 400 `MALFORMED_REQUEST` |
| `target_instance_id` không nằm trong allowlist | 400 `INSTANCE_NOT_ALLOWED` |
| `bytes` bằng 0 | 400 `UPLOAD_EMPTY` |
| `bytes` vượt `BACKUP_ALLOC_MAX_BYTES` | 413 `PAYLOAD_TOO_LARGE` |
| Hết ngân sách staging | 503 `ALLOCATION_LIMIT` |
| Bắt đầu upload mới hoặc hủy, trong lúc upload hiện tại của administrator này đang được kiểm tra | 409 `UPLOAD_BUSY`; không có gì thay đổi |
| Phần dài hoặc ngắn hơn yêu cầu | 422 `PART_LENGTH_MISMATCH` |
| Phần không đúng thứ tự hoặc vượt quá cuối file | 409 `PART_OUT_OF_ORDER` |
| Gửi lại một phần đã lưu: cùng digest / khác digest | 200 / 409 `PART_CONFLICT` |
| Digest không khớp nội dung | 422 `PART_CHECKSUM_MISMATCH` |
| Gửi một phần chậm hơn `BACKUP_UPLOAD_TIMEOUT_SECS` | 408 `REQUEST_TIMEOUT` |
| `complete` khi chưa đủ byte | 409 `UPLOAD_INCOMPLETE` |
| Không ghi được audit khi `complete` | 503 `AUDIT_UNAVAILABLE`; không có package, các phần được giữ và có thể gọi lại |
| Không đọc được database hoặc không ghi được file | 503 `STORE_UNAVAILABLE`; phiên được giữ và có thể gọi lại |
| Upload không tồn tại, hết hạn, đã giải phóng hoặc của administrator khác | 404 `UPLOAD_NOT_FOUND` |

Một phần bị lỗi không làm thay đổi gì, nên có thể gửi lại. Mỗi administrator có một phiên upload: phiên mới kết thúc phiên cũ, trừ khi phiên cũ đang được kiểm tra. Phiên sống tối đa 2 giờ và chỉ nằm trong bộ nhớ: sau khi API khởi động lại, upload phải bắt đầu lại từ đầu. Gọi lại `complete` trong lúc đang kiểm tra sẽ chờ cùng kết quả đó; ZIP bị từ chối trả lại cùng mã 422. Trạng thái, package và audit được ghi trong một transaction, nên không có package nào thiếu dòng audit.

`POST /backup/packages?target=<id>` vẫn còn cho `curl`: nhận cả file trong một request `Content-Type: application/zip`, nên bị giới hạn body của proxy chặn nếu file lớn. Cả hai cách đều ghi vào staging riêng, có giới hạn byte (`BACKUP_ALLOC_MAX_BYTES`), thời gian (`BACKUP_UPLOAD_TIMEOUT_SECS` cho một phần hoặc cho cả file) và số entry. Kiểm tra cấu trúc ZIP chạy trước mọi thao tác khác: từ chối entry không phải Stored, đường dẫn tuyệt đối, `..`, backslash, NUL, symlink, tên trùng hoặc xung đột hoa/thường, entry không khai báo trong manifest, cờ mã hóa ZIP, thiếu manifest. Thành công trả `201 {package}`, lỗi trả 422 kèm mã lý do và file bị giải phóng. Upload không chạm dữ liệu instance đích.

**Preflight.** `POST /backup/preflight` `{package_id, target_instance_id}` chạy đồng bộ và chỉ đọc: kiểm tra tag của manifest, giải mã và kiểm tra checksum từng thành phần (kết quả giải mã bị bỏ), phiên bản định dạng, và tương thích với đích (PG major, đầu migration của ứng dụng, `auth.schema_migrations`, `storage.migrations` phải khớp; không ánh xạ ID, URL hay bucket). Verdict `passed` hiển thị nguồn, đích, môi trường, phạm vi thành phần, tác động thay thế (số lượng hiện tại so với trong package) và cảnh báo; kết quả được lưu cùng package.

**Restore.** `POST /backup/restore` `{package_id, target_instance_id, confirm_target}` kèm `Idempotency-Key`. Yêu cầu: preflight `passed` cho đúng đích đó, package chưa hết hạn, `confirm_target` bằng id đích, instance rảnh (một job active cho mỗi instance, nếu không `409 INSTANCE_BUSY`). Worker:

1. `recovery_point`: capture đích thành package `recovery_point` bằng cùng pipeline backup. Lỗi ở đây: job `failed`, đích chưa bị thay đổi.
2. `db_apply`: giải mã vào thư mục tạm 0700, kiểm tra danh sách TOC của `pg_restore` (chỉ `TABLE DATA` và `SEQUENCE SET` trong bảng cho phép), rồi một phiên `psql --single-transaction` thực hiện TRUNCATE (không CASCADE) các bảng trong phạm vi và các bảng `auth.*` đã liệt kê, nạp dữ liệu và đối chiếu số dòng.
3. `storage_apply`: tạo hoặc cập nhật bucket, upsert từng object, xóa object và bucket đích không có trong package.
4. `verify`: liệt kê và tải lại object đích, so tên, kích thước, SHA-256, và đếm lại bảng DB.
5. Lỗi hoặc timeout ở bước 2-4: `rollback` từ recovery point (ngân sách thời gian riêng). Rollback thành công: job `failed` với `ROLLED_BACK`, audit `rollback.applied`. Rollback lỗi: job `recovery-required` với `ROLLBACK_FAILED` và id recovery point. Nếu tiến trình chết sau khi đích đã bị chạm, reconciler và sweeper chuyển job sang `recovery-required` (`INTERRUPTED_AFTER_TARGET_CHANGE`) thay vì `failed`. Không bao giờ báo thành công một phần.

**Thu hồi thông tin xác thực OAuth (MCP).** Trong cùng phiên `psql --single-transaction` của bước `db_apply`, sau khi nạp dữ liệu, hệ thống đánh dấu mọi authorization code OAuth là đã dùng (`used_at`) và thu hồi mọi access token và refresh token OAuth (`revoked_at`) trong `public.oauth_authorization_codes`, `public.oauth_access_tokens`, `public.oauth_refresh_tokens` (SQL `RESTORE_CREDENTIAL_INVALIDATION` trong `apps/api/domain_backup/src/infra/supabase/pg_restore.rs`). Nhờ vậy token đã bị thu hồi sau thời điểm backup không thể sống lại. Hệ quả: sau mọi lần restore, tất cả MCP client phải kết nối lại (chạy lại luồng OAuth). Client đã đăng ký (`oauth_clients`) được giữ. Mỗi câu lệnh có điều kiện `to_regclass(...) IS NOT NULL`, nên không làm gì khi bảng không tồn tại. Bảng OAuth chỉ có trong backup khi `app_schemas` của instance chứa schema mà migration `domain_auth` tạo ra chúng (mặc định `public`); nếu không, restore không mang chúng về và cũng không cần thu hồi. Rủi ro còn lại (quyết định D2): credential dự phòng `mcp_` (`mcp_credentials`) **không** bị thu hồi; một credential bị thu hồi sau thời điểm backup sẽ có hiệu lực lại cho đến khi hết hạn (tối đa 8 giờ), nên operator cần thu hồi lại tại trang **Authorization** (`/admin/authorization`) sau restore. Xem thêm [mcp.md](mcp.md).

**Production.** Restore vào instance `environment: production` bị tắt trong code: capability `restore=false` và API trả `PRODUCTION_RESTORE_DISABLED`. Chỉ gỡ sau restore drill và các điều kiện ở mục 7.

**Hết hạn.** Package tạo bởi backup và recovery point giữ 30 ngày; package upload giữ 24 giờ. File hết hạn được allocation cleaner xóa, dòng job vẫn giữ; download và restore kiểm tra `expires_at`.

**Audit.** Mọi thao tác backup, upload, preflight, restore, download và rollback ghi dòng audit trước side effect (actor, instance nguồn và đích, job, package, thời gian, kết quả, mã lý do). Sự kiện mới: `job.succeeded`, `job.recovery_required`, `package.uploaded`, `preflight.passed`, `preflight.rejected`, `restore.confirmed`, `recovery_point.created`, `rollback.applied`, `rollback.failed`, `download.granted`. Credential, token, mật khẩu và nội dung dữ liệu không xuất hiện trong audit, log, response, metric hay web bundle. Audit giữ vĩnh viễn, chỉ ghi thêm.

## 10. Yêu cầu phi chức năng chi tiết (từ thiết kế U1 localhost)

Phạm vi U1 là localhost-only; chưa có SLO số, RPO/RTO hay dataset size được phê duyệt. Các giới hạn số chỉ được đặt sau benchmark và owner approval; thiếu giá trị vận hành bắt buộc thì từ chối thay vì dùng default không giới hạn.

### 10.1 Bảo mật

- Mọi endpoint yêu cầu actor xác thực và role administrator, kiểm tra server-side trước khi chạm configuration/job/metadata; mỗi lần đọc job kiểm tra quyền trên resource.
- API chỉ nhận configured instance ID thuộc server allowlist; từ chối mọi endpoint, connection string, credential hoặc service-role key từ browser.
- Credentials chỉ resolve trong server-side secret/config boundary; không xuất hiện trong response, browser bundle, error, audit, log hay metric (kiểm tra bằng secret-canary scan).
- Backup staging chỉ ghi vào private server-side storage, mã hóa at-rest, least-privilege; không có public URL/download route. Staging chỉ bắt đầu khi byte/time/temp limits, expiry, cleanup policy và storage protection đều hữu hạn và hợp lệ.
- Idempotency key lưu dạng digest scoped theo actor+operation; raw key không lưu/log. Adapter errors ánh xạ thành stable safe reason code; không lộ raw upstream response, SQL rows, auth data hay object bytes.
- Audit trước side effect nhạy cảm: nếu audit store không khả dụng thì từ chối thao tác. Audit chỉ chứa actor/source/job/time/digest/outcome/reason code.
- Transport admin↔API, API↔database, API↔object store dùng TLS; exception local loopback không mã hóa chỉ giới hạn localhost và không mang sang remote deployment.

### 10.2 Độ tin cậy

- Job được persist trước khi API trả accepted; persistence failure không tạo response accepted hoặc job giả.
- Worker chỉ transition theo expected status/state version; idempotency chống duplicate submit; retry chỉ cho lỗi transient trên thao tác idempotent.
- Timeout, crash hoặc kết quả adapter không rõ giữ job ở trạng thái non-success; không suy luận success từ file tồn tại hay process exit.
- Job backup U1 chỉ kết thúc `incomplete` hoặc `failed`; không có trạng thái `succeeded` cho database-only slice vì Auth/Storage bắt buộc chưa được capture.
- Staging có finite expiry và durable cleanup/reconciliation nhận diện orphan sau crash; cleanup retry bounded, lỗi không bỏ qua. Trước khi cơ chế này được thiết kế/tested, real-data staging bị disable.
- Recovery/lease/restart semantics chưa chứng minh thì không claim automatic job resume hay exactly-once processing.

### 10.3 Quan sát hệ thống

- Structured events ghi job/correlation ID, actor ID, configured source ID, operation, from/to state, safe reason code, timestamp và digest/byte count nếu có. Tuyệt đối không ghi credential, token, password, connection string, raw DB row, object content, raw idempotency key hay upstream error body.
- Error projection dùng stable safe code/message key + correlation/job ID cho admin; raw adapter detail chỉ giữ ở kênh bảo vệ nếu policy phê duyệt.
- Metrics: đếm job theo operation/status, component capability unavailable, duration, bytes staging, cleanup success/failure, configured-limit rejection. Không dùng actor ID, secret, object key, email, raw path hay data content làm label. Không báo progress percentage nếu không có counter completed/total đáng tin.
- Alerting/SLO thresholds chưa đặt (workload localhost); trước production cần owner xác nhận SLI/SLO/RPO/RTO. Tracing propagate correlation ID; span attributes chỉ dùng operation/component/status/code.

### 10.4 Hiệu năng và mở rộng

- API create-job chỉ làm authentication, allowlist/config validation, idempotency và durable commit; capture/archive chạy ngoài HTTP request với deadline hữu hạn từ cấu hình.
- Worker tuân thủ finite whole-job, per-operation, temp-byte, archive-byte, concurrency và staging-expiry limits; không dùng "unbounded localhost" làm fallback.
- Progress chỉ phát khi có số liệu đo thực; không giả lập phần trăm. Backup chỉ đọc/copy phần cần thiết cho database slice; không giữ toàn bộ raw rows trong process hay job metadata.
- U1 không yêu cầu multi-process/multi-host coordination; local Tokio execution không được mô tả như scale-out hay crash-recovery guarantee. Mọi giới hạn/throughput benchmark trên dataset/fixture đại diện trước khi mở rộng; nếu cần nhiều worker/host, dataset vượt staging budget hoặc nhiều instance đồng thời thì phải bổ sung thiết kế concurrency/lease, streaming, backpressure và recovery trước.

## 11. Lịch sử chính sách backup

- **Chính sách S3 thủ công (intent 261116, đã thay thế):** backup thủ công vào S3 bucket `backup-system`, giữ đến khi xóa tay, operator có server access restore vào cùng môi trường theo kiểu thay thế, capture best-effort kèm kiểm tra toàn vẹn archive. Không hỗ trợ backup theo lịch, retention tự động, restore khác môi trường hay snapshot nhất quán xuyên store. Chính sách này đã được thay bằng luồng ZIP qua admin UI mô tả ở các mục 1–8.
- **Phạm vi U1 (intent 261117):** lát localhost database-only; job chỉ terminal `incomplete` hoặc `failed`; artifact incomplete không downloadable; real-data staging disabled đến khi cleanup/reconciliation sau crash được chứng minh.

## 12. Trạng thái triển khai U1 và điều kiện tiếp tục

> Lịch sử: mục này ghi nhận điểm dừng của lượt Code Generation đầu tiên. Các điều kiện tiếp tục đã được giải quyết trong thiết kế đã duyệt và các work unit WU-01..WU-14; trạng thái hiện tại nằm ở mục 14.

Code Generation U1 kết thúc mà không thay đổi mã nguồn ứng dụng nào (không sửa source, schema/migration, manifest hay UI; không chạy test trong lượt đó). Nguyên nhân dừng:

1. Chưa quyết định owner persistence/migration và thiết kế cleanup/reconciliation bền vững có thể phục hồi.
2. Mâu thuẫn contract/schema: contract công khai enum `queued | running | succeeded | failed | recovery-required`, trong khi functional spec và reliability design cho phép `incomplete` khi có artifact — chưa có mapping được phê duyệt.
3. Chưa xác nhận schema/migration ownership, durable orphan index/cleanup mechanism, DB migration ownership và provider staging.

Điều kiện tiếp tục: cần plan/design cập nhật và được phê duyệt giải quyết các mục trên trước khi quay lại Code Generation. Baseline suite được ghi nhận tại thời điểm đó: 8 lỗi `domain_posts`, 2 ignored do thiếu Docker trên Windows; các crate khác pass.

## 13. Bối cảnh dự án liên quan

- Brownfield: Rust API gateway + Supabase self-hosted; đợt đầu chỉ phát triển và kiểm thử localhost, không hỗ trợ restore production, không có bước phát hành/release riêng.
- Thực hành nhóm: `test-after`, triển khai rồi kiểm thử từng lớp, mục tiêu bao phủ dòng 80%, CI xanh trước khi hợp nhất. CI/coverage tại thời điểm ghi nhận tạm vô hiệu hóa; cơ chế coverage/CI phải được khôi phục hoặc xác minh trước khi tiêu chí chất lượng được coi là khả thi.
- Tài liệu coverage-report-failure (intent 261116-coverage-report-failure) thuộc CI coverage (`grcov` binary-path), không liên quan backup-restore và được giữ nguyên ngoài feature này.

## 14. Cấu hình và triển khai

Trạng thái mô tả ở mục 9; các điểm dưới đây chưa được xác minh trên một lần triển khai thực tế.

### 14.1 Thành phần

- **API** (`apps/api/domain_backup`, mount `Mount::AdministratorIngress` dưới `/backup`): `GET /backup/status`, `GET /backup/instances`, `POST` và `GET /backup/jobs`, `GET /backup/jobs/{id}`, `GET /backup/jobs/{id}/download`, `POST /backup/packages?target=<id>`, `POST /backup/uploads`, `PUT /backup/uploads/{id}/parts/{n}`, `GET` và `DELETE /backup/uploads/{id}`, `POST /backup/uploads/{id}/complete`, `POST /backup/preflight`, `POST /backup/restore`. Mọi route chỉ dành cho administrator; kiểm tra role, `Host`, TLS (`X-Forwarded-Proto: https` khi bind không phải loopback) rồi `Origin` (cho `POST`, `PUT` và `DELETE`).
- **Capture** (`infra/supabase/pg_capture.rs`) và **restore** (`infra/supabase/pg_restore.rs`) dùng `pg_dump`, `pg_restore`, `psql` major 15 và Storage API của instance; mật khẩu truyền qua biến môi trường `PG*` của tiến trình con, không qua argv.
- **Package** (`package/`): mã hóa AES-256-GCM, manifest, kiểm tra an toàn ZIP.
- **Staging**: thư mục `BACKUP_STORAGE_ROOT` (mode 0700), allocation ledger, reconciler, cleaner, sweeper và khóa namespace trong `domain_backup`.
- **UI admin** (`apps/web/src/app/admin/backup`): trạng thái, chọn instance, tạo job, danh sách và chi tiết job, nút tải xuống, panel restore (upload, preflight, gõ lại id đích để xác nhận).
- **Job**: persist trước khi trả 202, idempotency key lưu dạng digest, một job active cho mỗi instance, worker chạy ngoài request.

### 14.2 Cấu hình và triển khai

- **Bật**: `BACKUP_ENABLED=true`. Bảng đầy đủ các khóa `BACKUP_*`, giá trị mặc định, khoảng cho phép và lý do `disabled_reason` nằm trong mục "Backup and restore configuration" của `README.md` (nguồn: `apps/api/domain_backup/src/domain/config.rs`). Cấu hình sai thì backup tắt với `INVALID_CONFIG`, không ảnh hưởng phần còn lại của CMS. Khi mọi cấu hình khác hợp lệ nhưng khóa mã hóa thiếu hoặc không dùng được thì lý do là `KEY_UNAVAILABLE`; log của API ghi tên cấu hình và mã lỗi, không ghi nội dung hay đường dẫn.
- **Secrets** (Docker secret dạng file, mode 0600 hoặc 0400 trên host): `backup_instances` (mảng JSON gồm `id`, `label`, `environment`, `db_url`, `storage_url`, `service_role_key`, `app_schemas`; môi trường không phải `local` cần `sslmode=require` hoặc `verify-full` và Storage URL `https`) tại `/run/secrets/backup_instances`; `cms_encryption_key` (base64 của 32 byte) tại `/run/secrets/cms_encryption_key`, đường dẫn đặt bằng `CMS_ENCRYPTION_KEY_FILE`. Key id được tính từ chính khóa (`cms-` và 16 ký tự hex), không cần đặt, và được ghi vào manifest. Tạo khóa: `openssl rand -base64 32`.
- **Khóa backup cũ (transition only, chỉ dùng khi chuyển đổi)**: `BACKUP_ENCRYPTION_KEY_ID` và `BACKUP_ENCRYPTION_KEY_FILE` chỉ để mở package cũ, không bao giờ mã hóa và không thay thế khóa chung. File khóa cũ cũng phải có mode 0600 hoặc 0400. Các bước nâng cấp: [README của docker-swarm](../../deployments/docker-swarm/README.md#upgrade-to-one-encryption-key).
- **Volume**: named volume `backup_staging` gắn tại `BACKUP_STORAGE_ROOT` (`/var/lib/my-cms/backup-staging`), mode đúng 0700; image tạo sẵn thư mục này.
- **Một replica**: service `my-cms-api` chạy đúng một replica vì staging nằm trên node và khóa namespace là file lock.
- **Image**: `apps/api/Dockerfile` và `deployments/docker-swarm/apps/Dockerfile.fast` cài `postgresql-client-15` từ PGDG; major phải khớp Postgres của Supabase (15).
- **Mạng**: `HOST=0.0.0.0` là transport "proxied": cần `BACKUP_ALLOWED_HOSTS` và `X-Forwarded-Proto: https` từ Traefik; cổng API chỉ publish trên `127.0.0.1`. Router Traefik `api-backup` không dùng `api-buff` để giới hạn body 50 MB không chặn upload.
- **Cục bộ không qua proxy**: bind `HOST=127.0.0.1`, request gửi `Host: localhost:8989` và không có `Origin`.
- **CLI offline**: `my-cms-api backup decrypt <zip> <out-dir>` dùng khóa chung (`CMS_ENCRYPTION_KEY_FILE`, mặc định `/run/secrets/cms_encryption_key`), khóa backup cũ (transition only), hoặc cả hai. Để đọc package cũ chỉ với khóa cũ: để trống `CMS_ENCRYPTION_KEY_FILE` (trong container: `-e CMS_ENCRYPTION_KEY_FILE=`) và không có file nào tại đường dẫn mặc định. Mọi khóa được kiểm tra trước khi tạo `<out-dir>`; các mã lỗi của khóa nằm trong [README của docker-swarm](../../deployments/docker-swarm/README.md#encryption-key). Lệnh kiểm tra an toàn ZIP và mọi checksum rồi ghi `manifest.json` cùng các thành phần đã giải mã vào `<out-dir>` (phải chưa tồn tại, mode 0700). Không kết nối database hay mạng; lệnh con khác in hướng dẫn và thoát khác 0. Quy trình drill: `docs/development/backup-restore-drill.md`.
- **Khóa mã hóa**: giữ một bản sao offline, tách khỏi backup; mất khóa thì mọi package tạo bằng khóa đó không thể giải mã. Package đã tải xuống không hết hạn: giữ khóa cũ cùng key id của nó chừng nào còn cần package cũ. Khi thay khóa chung, khai báo khóa trước đó bằng `CMS_PREVIOUS_ENCRYPTION_KEY_FILE` (chỉ để đọc).

### 14.3 Câu hỏi và hạng mục còn mở (không được coi là đã quyết)

- **Q-06**: RPO/RTO. **Q-07**: chính sách production (restore production đang tắt). **Q-12**: CI hiện không chạy test `--ignored`, nên không có tuyên bố CI xanh cho các test cần Docker.
- **Audit retention**: thời hạn lưu `backup_audit` chưa được owner quyết định; bảng chỉ thêm, không bị xóa bởi retention của job.
- **Giới hạn đã biết**: package được mã hóa từng thành phần trong bộ nhớ, tối đa 256 MiB; chưa có backup theo lịch; `migrate down` và `migrate status` chỉ bao phủ migrator của posts nên không có đường rollback bằng CLI cho bảng backup (RK-08); kiểm tra owner-only ACL trên Windows chưa được xác minh.
