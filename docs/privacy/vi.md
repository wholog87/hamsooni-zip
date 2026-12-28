# Chính sách quyền riêng tư của Hamsooni Zip

Chính sách này áp dụng cho Hamsooni Zip.

Cập nhật lần cuối: 2026-11-27. Chính sách này được đặt trong kho GitHub chính thức tại `PRIVACY.md`. Các ngôn ngữ khác nằm trong `docs/privacy/`.

## Tóm tắt một dòng

Hamsooni Zip không thu thập thông tin cá nhân.

Ứng dụng không gửi thông tin qua internet.

Tạo và giải nén tệp nén chỉ diễn ra trên máy tính này.

## Thu thập và gửi đi

Hamsooni Zip không tạo tài khoản.

Ứng dụng không thu thập tên, email, vị trí hay mã nhận dạng quảng cáo.

Nhật ký sử dụng không được gửi tới máy chủ bên ngoài.

Ứng dụng không kết nối để kiểm tra bản cập nhật.

Tính đến 2026-11-27, ứng dụng này không có chức năng gửi yêu cầu qua internet. Hướng dẫn về thư mục đám mây chỉ xem đường dẫn và thuộc tính tệp. Không dùng mạng.

## Tệp chỉ lưu trên máy tính này

Mật khẩu không được lưu trong Cài đặt.

Các cài đặt bạn chọn chỉ lưu trên máy tính này.

Vị trí mặc định là:

Nếu đặt tệp `hamsooni-zip.portable` cạnh exe, cài đặt được lưu cạnh exe với tên `hamsooni-zip.settings`.

- Cài đặt: `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Danh sách lịch: `schedules.txt` trong cùng thư mục
- Nhật ký chạy lịch: `schedule-log.txt` trong cùng thư mục
- Nếu bật mật khẩu sao lưu theo lịch: `sched-pw-<số>.bin` trong cùng thư mục (mật khẩu được khóa bằng bảo vệ dữ liệu Windows (DPAPI) để chỉ người dùng Windows này trên PC này mở được. Nó bị xóa khi xóa lịch hoặc tắt mật khẩu)
- Nếu khóa cài đặt đang bật: `settings-lock.txt` trong cùng thư mục (chỉ hàm băm và muối, không phải mật khẩu) và `settings-lock.fail`
- Thư mục tạm: `%LOCALAPPDATA%\HamsooniZip\tmp` (được dọn khi việc kết thúc hoặc lần mở sau)
- Bản ghi sự cố: `%LOCALAPPDATA%\HamsooniZip\crash` (không tạo khi dùng bình thường; tối đa 5 tệp)

Nếu bật nén theo lịch, một tác vụ người dùng được đăng ký trong Bộ lập lịch tác vụ Windows. Xóa lịch hoặc gỡ ứng dụng được thiết kế để cũng xóa tác vụ đó.

Nếu dùng sao lưu theo lịch, theo mặc định một tệp văn bản ghi chép sao lưu (`_햄순이zip 백업 기록.txt`) được đưa vào bên trong tệp sao lưu. Bản ghi có thể chứa thời gian sao lưu, tên lịch, tên tệp dưới dạng đường dẫn tương đối theo thư mục được sao lưu và kết quả từng tệp; không có tên người dùng hay tên PC. Bản ghi chỉ được lưu trên thiết bị của bạn hoặc ở nơi lưu bạn đã chọn, và nhà phát hành không nhận hay thu thập nó. Nhật ký lịch trên PC này (`schedule-log.txt`) chỉ giữ số lượng và kết quả, không có tên tệp. Bạn có thể tắt tính năng này cho từng lịch.

Nếu dùng sửa ZIP, thư mục `Hamsooni Zip recovered` có thể xuất hiện trong Documents chỉ khi có tệp đã sửa. Thư mục đó có thể còn lại sau khi gỡ ứng dụng.

Các tệp nén bạn tạo hoặc giải nén nằm ở vị trí bạn chọn. Ứng dụng không gửi chúng ra ngoài.

Tệp cài đặt chứa các giá trị như chủ đề, ngôn ngữ, chế độ (Dễ, Bình thường, Chi tiết) và lựa chọn màn hình. Nếu bạn thêm thư mục lưu yêu thích, các đường dẫn đó cũng được lưu. Nhật ký lịch có thể giữ kết quả việc và đường dẫn. Các tệp này chỉ nằm trên máy tính này.

## ZIP có mục lục và mục lục theo lịch (tùy chọn)

Chỉ khi bạn chọn ZIP có mục lục, hoặc bật đưa mục lục vào khi sao lưu theo lịch, tệp nén mới có thể chứa tệp mục lục (`AI_INDEX.json` và tương tự). Mục lục có thể chứa đường dẫn tương đối bên trong tệp nén, kích thước, loại và ghi chú bạn đã viết, và tùy cài đặt có thể gồm thời gian sửa đổi và một phần giá trị kiểm tra. Mục lục chỉ được lưu bên trong tệp nén bạn tạo, và nhà phát hành không nhận hay thu thập nó. Nếu chọn công khai mục lục, mục lục và ghi chú có thể được đọc dù không biết mật khẩu. Nếu bạn tải tệp nén hoặc mục lục lên dịch vụ AI hoặc đám mây, nội dung đó có thể được chuyển tới dịch vụ đó; ứng dụng không tải lên thay bạn.

## Bản ghi sự cố

Bản ghi sự cố chỉ được ghi khi chương trình dừng bất ngờ, hoặc khi bạn chọn lưu thông tin chẩn đoán.

Bản ghi gồm các giá trị dùng để tìm nguyên nhân, như phiên bản ứng dụng, mã nhận dạng commit, phiên bản Windows, dung lượng bộ nhớ, tên bộ xử lý, số nhân và loại việc.

Đường dẫn tệp bị che. Mật khẩu không được đưa vào.

Ứng dụng không gửi các bản ghi này qua internet. Chúng chỉ ở trên máy tính này, trừ khi bạn tự sao chép tệp.

## Quét mã độc (tùy chọn)

Chỉ khi bạn bật tính năng này, nội dung tệp nén mới được đưa cho giao diện diệt virus đã cài trên máy tính này (Windows AMSI).

Tệp không được giải nén ra đĩa trước.

Hamsooni Zip không gửi nội dung đó qua internet.

Virus diệt theo quy tắc riêng của nó thì theo hướng dẫn của sản phẩm đó.

## Trẻ em

Ứng dụng này không dành riêng cho trẻ em.

Ứng dụng không hỏi tuổi, không tạo tài khoản trẻ em và không thu thập vị trí hay danh bạ.

## Liên hệ

Liên hệ: email wholog.kr@gmail.com

Tên nhà phát hành: Wholog

## Thay đổi

Nếu chính sách này thay đổi, ngày trên tài liệu này sẽ được cập nhật.

Hiện không có thiết kế để thêm chức năng mạng. Nếu có thay đổi như vậy, chính sách này sẽ được cập nhật trước.
