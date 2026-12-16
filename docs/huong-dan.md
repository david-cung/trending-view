# Trending View — Tìm video nhiều lượt xem trên kênh YouTube nhỏ

[English README](../README.md) · [Video hướng dẫn 28 giây](promo/Trending-View-16x9.mp4?raw=true)

Giả sử bạn muốn viết một tập hoạt hình về công sở. Bạn muốn tìm các video
có ít nhất **100.000 lượt xem** trên kênh **dưới 50.000 người đăng ký**,
sau đó xem chủ đề nào có thể phù hợp với người trưởng thành tại Mỹ.

## Chuẩn bị nguồn dữ liệu

Nếu chưa chạy ứng dụng, xem [yêu cầu môi trường](../README.md#requirements)
và [cách chạy từ mã nguồn](../README.md#quick-start). Để chuyển sang tiếng
Việt, vào **Settings → Interface language**, chọn **Tiếng Việt** rồi lưu.

1. Vào **Cài đặt → Nhà cung cấp dữ liệu**, chọn **yt-dlp**.
2. Nếu ứng dụng chưa tự nhận diện yt-dlp, điền đường dẫn đầy đủ tới
   `yt-dlp.exe` trên Windows hoặc `yt-dlp` trên macOS và Linux trong ô
   **Đường dẫn binary yt-dlp**.
3. Bấm **Lưu**, sau đó **Kiểm tra kết nối**. Nguồn này thu thập thông tin
   công khai về kênh và video, không cần API key và không tải tệp phim hay âm thanh.

## Tạo chiến dịch tìm kênh hoạt hình

Trong **Tổng quan**, mở danh mục ngách ở góc trên bên phải và chọn
**Hoạt hình**. Nhập `office animation` vào **Từ khóa gốc**, đặt số kênh
mục tiêu rồi bấm **Bắt đầu chiến dịch**. Ứng dụng sẽ tìm kênh và video, lưu
kết quả trên máy và hiển thị tiến độ.

Với yt-dlp, phần **Khu vực của từ khóa** giúp chọn từ trong từ điển.
Chọn Mỹ ở đây chưa cho biết người xem thực tế sống ở đâu.

## Kết hợp bộ lọc trong Video

| Trường | Giá trị | Mục đích |
| --- | --- | --- |
| Chiến dịch | Chọn chiến dịch vừa chạy | Giới hạn kết quả trong lần thu thập này |
| Lượt xem video tối thiểu | `100000` | Giữ video có từ 100.000 lượt xem |
| Người ĐK kênh tối đa | `49999` | Loại kênh có từ 50.000 người đăng ký |
| Người trưởng thành tại Mỹ | Bật khi muốn thu hẹp chủ đề | Tìm cả chủ đề đời sống người lớn và bối cảnh Mỹ |

Nhập số liền nhau, không dùng dấu chấm phân cách hàng nghìn. Các điều kiện
được áp dụng đồng thời. Nếu có ít kết quả, thử tắt bộ lọc khán giả để xem
riêng các video đạt hai ngưỡng số liệu.

![Bảng Video bằng tiếng Anh với các dòng dữ liệu minh họa có nhãn MOCK](promo/videos.png)

Trong ví dụ mô phỏng, video có 360.000 lượt xem trên kênh có 12.000 người
đăng ký. Cột **Xem / người ĐK** cho kết quả **30**. Để biết video có vượt
mức thông thường của kênh hay không, hãy so sánh thêm các video cùng định
dạng và có thời gian đăng tương đương. Dấu `—` cho biết thiếu dữ liệu.

## Từ đoạn trích đến ý tưởng kịch bản

Sau khi bật **Người trưởng thành tại Mỹ**, bấm **Vì sao phù hợp** để xem
hai đoạn trích từ tiêu đề hoặc mô tả. Ví dụ, một đoạn nói về buổi phỏng vấn,
đoạn còn lại nhắc đến văn phòng Mỹ. Bạn có thể phát triển câu chuyện riêng
từ câu hỏi **“Chuyện gì xảy ra nếu người phỏng vấn lại là sếp cũ?”**

Bộ lọc đánh giá nội dung. Để xác nhận tuổi và nơi ở của người xem, bạn cần
quyền truy cập YouTube Analytics của kênh.

Chọn **Thêm vào theo dõi** để lưu từng video hoặc **Xuất kết quả đã lọc**
để lưu cả danh sách dưới dạng CSV, Excel hoặc JSON.
