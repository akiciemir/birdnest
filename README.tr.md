<a id="readme-top"></a>

[![Contributors][contributors-shield]][contributors-url]
[![Forks][forks-shield]][forks-url]
[![Stargazers][stars-shield]][stars-url]
[![Issues][issues-shield]][issues-url]
[![License][license-shield]][license-url]

<br />
<div align="center">
  <a href="https://github.com/akiciemir/birdnest">
    <img src="assets/logo.svg" alt="Logo" width="80" height="80">
  </a>

  <h3 align="center">BirdNest</h3>

  <p align="center">
    Windows için sunucusuz, telefon numarası ve e-posta istemeyen bir mesajlaşma uygulaması.
    <br />
    <a href="#usage"><strong>Belgelere göz at »</strong></a>
    <br />
    <br />
    <a href="https://github.com/akiciemir/birdnest/releases/latest">İndir</a>
    &middot;
    <a href="https://github.com/akiciemir/birdnest/issues/new?labels=bug">Hata Bildir</a>
    &middot;
    <a href="https://github.com/akiciemir/birdnest/issues/new?labels=enhancement">Özellik İste</a>
    <br />
    <a href="README.md">English</a> | Türkçe
  </p>
</div>

<details>
  <summary>İçindekiler</summary>
  <ol>
    <li><a href="#about-the-project">Proje Hakkında</a><ul><li><a href="#built-with">Kullanılan Teknolojiler</a></li></ul></li>
    <li><a href="#getting-started">Başlarken</a><ul><li><a href="#prerequisites">Gereksinimler</a></li><li><a href="#installation">Kurulum</a></li></ul></li>
    <li><a href="#usage">Kullanım</a></li>
    <li><a href="#roadmap">Yol Haritası</a></li>
    <li><a href="#contributing">Katkı</a></li>
    <li><a href="#license">Lisans</a></li>
    <li><a href="#contact">İletişim</a></li>
    <li><a href="#acknowledgments">Teşekkürler</a></li>
  </ol>
</details>

<a id="about-the-project"></a>

## Proje Hakkında

![BirdNest'te bir sohbet](docs/screenshots/chat-tr.png)

BirdNest, Windows için bir mesajlaşma uygulamasıdır. Sunucusu yoktur, telefon numarası ya da e-posta istemez. Mesajlar Olm ile uçtan uca şifrelenir (Matrix'in kullandığı double ratchet, vodozemac kütüphanesiyle). Yalnızca iki bilgisayarda, şifreli bir veritabanında (SQLCipher) saklanır.

Aynı ağdaki (Wi-Fi, kablo ya da telefonun erişim noktası) iki bilgisayar doğrudan konuşur. İnternet üzerinden Tor kullanılır, böylece iki taraf da ötekinin IP adresini öğrenmez.

* **Bekliyor ve iletildi:** ulaşılamayan birine yazılan mesaj bekler, ikiniz de çevrimiçi olunca gider.
* **İki taraftan silme:** bir mesaj ya da bütün sohbet iki bilgisayardan da silinir.
* **Üç hesap türü:** Güvenli hesapta her sohbetin ayrıca kendi şifresi olur. Gizli hesap Windows Hello da ister, mesajları okununca kaybolur ve yalnızca Tor kullanır.
* Açarsanız **Bluetooth**: ortak ağ yokken yanınızdaki kişiler için.
* Bir bilgisayarda **en fazla 4 hesap**.
* **İmha şifresi:** giriş ekranına yazıldığında her şeyi siler.
* 24 kelime ve kurtarma şifresiyle **kurtarma**.
* **Tepsi:** hesap açıkken pencereyi kapatırsanız BirdNest tepside kalır.
* **Türkçe ve İngilizce, açık ve koyu tema.**

| Kilitli sohbet | Sayıyı karşılaştırma |
|---|---|
| ![Kilitli bir sohbet](docs/screenshots/locked-tr.png) | ![Kısa sayı](docs/screenshots/number-tr.png) |

<a id="built-with"></a>

### Kullanılan Teknolojiler

[![Rust][Rust-badge]][Rust-url]
[![egui][egui-badge]][egui-url]

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="getting-started"></a>

## Başlarken

<a id="prerequisites"></a>

### Gereksinimler

* Windows 10 ya da 11
* Yalnızca Gizli hesap için: Windows Hello (yüz, parmak izi ya da PIN)
* Yalnızca kaynaktan derlemek için: MSVC araç zinciriyle kararlı Rust ve [Strawberry Perl](https://strawberryperl.com/) gibi bir Windows Perl'ü (OpenSSL kaynaktan derlenir)

<a id="installation"></a>

### Kurulum

PowerShell'de çalıştırın:

```powershell
irm https://raw.githubusercontent.com/akiciemir/birdnest/main/install.ps1 | iex
```

Ya da kendiniz derleyin:

```powershell
git clone https://github.com/akiciemir/birdnest.git
cd birdnest
.\install.ps1 -FromSource
```

Betik son sürümü indirir (ya da derler), çalışan BirdNest'i kapatır, `birdnest.exe` dosyasını `%LOCALAPPDATA%\birdnest` klasörüne kopyalar, Başlat menüsüne kısayol ekler ve uygulamayı açar. `tor.exe` dosyasını da Tor Project'ten indirir, özetini karşılaştırır ve BirdNest'in yanına koyar. `-NoTor` ile bunu yapmaz, o zaman BirdNest yalnızca aynı ağda çalışır. Yönetici izni gerekmez. BirdNest Windows ile birlikte başlamaz.

Windows güvenlik duvarını sorabilir. **Erişime izin verin**, yoksa başkaları sizi bulamaz.

Kaldırmak için `uninstall.ps1` betiğini çalıştırın:

```powershell
irm https://raw.githubusercontent.com/akiciemir/birdnest/main/uninstall.ps1 | iex
```

Hesaplarınız ve sohbetleriniz `%USERPROFILE%\.config\aea\.birdnest` klasöründe kalır. Artık gerekmiyorsa bu klasörü silin. Sonradan geri getirilemez.

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="usage"></a>

## Kullanım

### İlk açılış

1. Başkalarının göreceği adı yazın ve **Normal**, **Güvenli** ya da **Gizli** modunu seçin. Bu seçim sonradan değişmez. Normal hesapta şifreniz bütün sohbetleri açar. Güvenli hesapta her sohbetin ayrıca kendi şifresi olur. Gizli hesap [aşağıda](#secret-account) anlatılıyor.
2. 24 kelimeyi kâğıda yazın, sonra **Yazdım, devam et** düğmesine basın.
3. Bir **kurtarma şifresi** belirleyin. Sonradan değişmez. Kelimelerle aynı kâğıda yazmayın.
4. **Kontrol sayısını** kelimelerin altına yazın. Kurtarma şifresini doğru yazıp yazmadığınızı ileride bu sayı gösterir.
5. **Ana şifrenizi** belirleyin. BirdNest'i her açışınızda bunu yazarsınız.
6. Bir **imha şifresi** belirleyin, sonra **Hesabı oluştur** düğmesine basın.

Şifreler en az 12 karakterdir ve birbirinden farklı olmalıdır.

### Kişi ekleme

1. İkiniz de **Kişi ekle** deyin. Karşınızdaki kişi **Yakındakiler** listesinde görünür.
2. Biriniz ötekinin yanındaki **Ekle** düğmesine basın. İki ekranda da kısa bir sayı çıkar.
3. Sayıları yan yana ya da telefonda karşılaştırın. Yalnızca aynıysa **Aynı**, değilse **Farklı** deyin.

Bu karşılaştırma önemlidir: sayılar farklıysa iki bilgisayarın arasına giren biri vardır ve kimse eklenmemelidir. Güvenli ve Gizli hesapta yeni sohbet için ayrıca bir şifre belirlersiniz.

### Uzaktaki birini ekleme

1. İkiniz de **Kişi ekle** ekranını açıp **Kodumu kopyala** deyin. Kodları birbirinize başka bir uygulamadan gönderin.
2. İkiniz de ötekinin kodunu yazıp **Ara** deyin. Ekranı açık tutun, birkaç dakika sürebilir.
3. Kısa sayıyı yukarıdaki gibi telefonda karşılaştırın.

Kodları gören biri mesajlarınızı okuyamaz ve birinizin yerine geçemez, çünkü sayılar tutmaz. Aynı ağda eklediğiniz kişilere de Tor ile ulaşılır; bunun için ikinizin de Tor açıkken bir kez bağlanmış olması yeter.

Tor baştan açıktır. Ayarlardaki **Uzaktaki kişiler** bölümünden kapatabilirsiniz. Tor çalışmazsa mesaj bekler. BirdNest internet üzerinden hiçbir zaman kendiliğinden doğrudan bağlantıya geçmez.

### Mesajlar

* **Enter** gönderir, **Shift+Enter** yeni satıra geçer.
* **bekliyor**, mesajın henüz karşı bilgisayara ulaşmadığını gösterir. İkiniz de çevrimiçi olunca kendiliğinden gider. **iletildi**, karşı bilgisayarın mesajı kaydettiğini gösterir. Okunduğu anlamına gelmez.
* Bir mesaja tıklayıp **İki taraftan da sil** diyebilirsiniz. Sohbet menüsünde **Sohbeti sil** ve **Kişiyi kaldır** vardır. Karşınızdaki kişiye ulaşılamıyorsa silme isteği de bekler.

<a id="secret-account"></a>

### Gizli hesap

* **Şifre ve Windows Hello:** açmak için ikisi de gerekir. Yüz, parmak izi ya da PIN sorulacağına Windows karar verir.
* **Bir kez okunur:** mesaj kapalı gelir. Tıklayınca iki bilgisayardan da silinir ve 30 saniye ya da siz sohbetten çıkana kadar ekranda kalır. Karşınızdakinin hesabı ne olursa olsun sizin gönderdikleriniz de böyledir.
* **Sohbet şifreleri** en az 16 karakterdir.
* **Yalnızca Tor:** yerel ağı ve Bluetooth'u hiç kullanmaz, aynı odadaki biriyle bile.
* **Görünmez:** çevrimiçi olduğunuzu kimse görmez, siz de başkalarınınkini görmezsiniz.
* **Ekran görüntüsü yok:** Windows bu pencereyi ekran görüntülerine ve kayıtlara almaz.

Windows PIN'inizi sıfırlarsanız Windows Hello'daki anahtar kaybolur. O zaman BirdNest ana şifreden sonra 24 kelimeyi ve kurtarma şifresini ister, sonra hesabı Windows Hello'ya yeniden bağlar.

### Kilitleme ve tepsi

Hesap açıkken pencereyi kapatırsanız BirdNest tepside kalır ve mesaj almaya devam eder. **Ctrl+L** hesabı kilitler. Kilitli BirdNest ağda görünmez ve mesaj almaz. Açık hesap yoksa pencereyi kapatmak uygulamadan çıkar.

**Ayarlar** bölümünden dili, renkleri ve şifrelerinizi değiştirebilir ya da yeni bir hesap açabilirsiniz (en fazla 4). Giriş ekranında tek bir şifre kutusu vardır: yazdığınız şifre hangi hesabınsa o açılır.

### İmha şifresi

Giriş ekranına yazıldığında bu bilgisayardaki BirdNest verisinin tamamını sormadan siler: bütün hesaplar, sohbetler ve anahtarlar. Hiçbiri geri getirilemez. Kişilerinizin bilgisayarlarından bir şey silmez.

### Kurtarma

Yeni bilgisayarda **Hesabım var** seçeneğine basıp 24 kelimeyi ve kurtarma şifresini yazın. Aynı kimliği geri alırsınız. **Sohbetleriniz ve kişileriniz geri gelmez**: onlar yalnızca eski bilgisayardadır. Kişilerinizi yeniden ekleyin. Onların tarafında kişi ve eski sohbet durur.

### Bilinen sınırlar

* Bluetooth ve Gizli hesap yenidir. Şimdiye kadar yalnızca otomatik testlerde denendi, iki bilgisayar arasında ya da gerçek bir Windows Hello ile değil. Tor gerçek ağda denendi, ama yalnızca tek bilgisayardaki iki kopya arasında.
* Ekran görüntüsü ya da değiştirilmiş bir uygulama, iki taraftan silmeyi boşa çıkarır. Gizli hesabın ekran görüntüsü engeli telefonla çekilen fotoğrafı durdurmaz.
* "İletildi" yazısı, Gizli hesapta bile karşı bilgisayarın o anda açık olduğunu gösterir.
* İnternet sağlayıcınız Tor kullandığınızı görebilir. Tor üzerinden bir mesaj çoğunlukla bir saniyeden kısa sürer, ama uzayabilir. Kodunuzu bilen biri BirdNest'inize ne zaman ulaşılabildiğini görebilir.
* BirdNest'te Bluetooth açıkken çevredeki cihazlar Bluetooth'unuzun açık olduğunu görebilir.
* Diğer hesaplarınız yalnızca ekranda gizlenir. Diski inceleyen biri veritabanı dosyalarından kaç hesap olduğunu görür.
* İmha, SSD'de eski baytların kalmadığını garanti edemez. Kalan bir parçayı açmak yine gerçek şifreyi ister. Önceden alınmış disk yedeği silinmez.
* Hesap açıkken aynı ağdaki biri, bu bilgisayarda BirdNest çalıştığını ve anahtarını görebilir. Mesajlarınızı ve adınızı göremez.
* **Kişi ekle** ekranı açıkken ağdaki herkes adınızı görür ve ekranınızda bir sayı çıkmasını sağlayabilir.
* Cihazları birbirinden yalıtan ağlarda (okul, kafe, misafir Wi-Fi) kişileriniz görünmez. Güvenlik duvarı izni yoksa siz de bulunmazsınız.
* Yalnızca genel (public) IP adresi dağıtan ağlarda çalışmaz.
* İki bilgisayar da aynı anda açık olmalıdır. Mesajı arada tutacak bir sunucu yoktur.
* İki bilgisayar VPN kullanıyorsa VPN adresleri yerel ağda duyurulabilir. BirdNest yerel ağda yalnızca IPv4 kullanır.
* Ağ kütüphanesi (iroh), bağlı bir kişinin duyurduğu adresleri yoklayabilir.
* Güvenli ve Gizli hesapta kişilerinizin adları ve yeni mesaj sayısı, hesap açıldıktan sonra sohbet şifresi olmadan okunabilir.
* Veri klasöründeki dosyalar birbirine bağlıdır. Biri silinir ya da bozulursa o hesap 24 kelimeyle bile açılmaz. Kelimeler kimliğinizi geri getirir, sohbetlerinizi değil.
* Ana şifreyi değiştirirken BirdNest, imha şifresine benzeyip benzemediğini anlayamaz. Bir yazım yanlışının birini ötekine çeviremeyeceğinden kendiniz emin olun.
* **Bağımsız bir güvenlik denetimi yapılmamıştır.** Güvenliğiniz buna bağlıysa BirdNest'e güvenmeyin.

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="roadmap"></a>

## Yol Haritası

- [x] Aynı ağda, uçtan uca şifreli birebir mesajlaşma
- [x] İki taraftan silme
- [x] Normal, Güvenli ve Gizli hesap, en fazla 4
- [x] İmha şifresi ve 24 kelimeyle kurtarma
- [x] Türkçe ve İngilizce, açık ve koyu tema, tepsi
- [x] Tor üzerinden internetten yazışma
- [x] Bluetooth
- [ ] İki taraf da seçerse internet üzerinden doğrudan bağlantı
- [ ] Linux, macOS ve Android

Önerilen özellikler ve bilinen sorunlar için [açık issue'lara](https://github.com/akiciemir/birdnest/issues) bakın.

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="contributing"></a>

## Katkı

Katkılarınızı bekliyoruz. Önce [CONTRIBUTING.md](CONTRIBUTING.md) dosyasını (İngilizce) okuyun, sonra:

1. Projeyi fork edin
2. Özellik dalınızı açın (`git checkout -b feature/AmazingFeature`)
3. Değişikliklerinizi commit edin (`git commit -m 'feat: add AmazingFeature'`)
4. Dalı push edin (`git push origin feature/AmazingFeature`)
5. Bir Pull Request açın

### En çok katkı verenler:

<a href="https://github.com/akiciemir/birdnest/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=akiciemir/birdnest" alt="contrib.rocks image" />
</a>

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="license"></a>

## Lisans

GPL-3.0 lisansıyla dağıtılır. Ayrıntılar için [`LICENSE.md`](LICENSE.md) dosyasına bakın.

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="contact"></a>

## İletişim

Emir Akıcı - [akici.is-a.dev](https://akici.is-a.dev) - [@akiciemir](https://github.com/akiciemir)

Proje Bağlantısı: [https://github.com/akiciemir/birdnest](https://github.com/akiciemir/birdnest)

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

<a id="acknowledgments"></a>

## Teşekkürler

* [egui](https://github.com/emilk/egui)
* [iroh](https://github.com/n0-computer/iroh)
* [vodozemac](https://github.com/matrix-org/vodozemac)
* [SQLCipher](https://www.zetetic.net/sqlcipher/)
* [Tor](https://www.torproject.org/). BirdNest, Tor anonimlik yazılımından bağımsız geliştirilir ve The Tor Project'ten bir güvence taşımaz.
* [OpenSSL](https://www.openssl.org/)
* [Argon2, RustCrypto](https://github.com/RustCrypto/password-hashes)
* [Alegreya Sans](https://github.com/google/fonts/tree/main/ofl/alegreyasans), SIL Open Font License 1.1 (rakamlar yazı tipinin kendi düz rakamlarına bağlandı)
* [Best-README-Template](https://github.com/othneildrew/Best-README-Template)
* [Img Shields](https://shields.io)

<p align="right">(<a href="#readme-top">başa dön</a>)</p>

[contributors-shield]: https://img.shields.io/github/contributors/akiciemir/birdnest.svg?style=for-the-badge
[contributors-url]: https://github.com/akiciemir/birdnest/graphs/contributors
[forks-shield]: https://img.shields.io/github/forks/akiciemir/birdnest.svg?style=for-the-badge
[forks-url]: https://github.com/akiciemir/birdnest/network/members
[stars-shield]: https://img.shields.io/github/stars/akiciemir/birdnest.svg?style=for-the-badge
[stars-url]: https://github.com/akiciemir/birdnest/stargazers
[issues-shield]: https://img.shields.io/github/issues/akiciemir/birdnest.svg?style=for-the-badge
[issues-url]: https://github.com/akiciemir/birdnest/issues
[license-shield]: https://img.shields.io/github/license/akiciemir/birdnest.svg?style=for-the-badge
[license-url]: https://github.com/akiciemir/birdnest/blob/main/LICENSE.md
[Rust-badge]: https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white
[Rust-url]: https://www.rust-lang.org/
[egui-badge]: https://img.shields.io/badge/egui-1E1E1E?style=for-the-badge&logo=rust&logoColor=white
[egui-url]: https://github.com/emilk/egui
