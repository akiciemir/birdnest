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
    A messenger for Windows without a server, phone number or e-mail.
    <br />
    <a href="#usage"><strong>Explore the docs »</strong></a>
    <br />
    <br />
    <a href="https://github.com/akiciemir/birdnest/releases/latest">Download</a>
    &middot;
    <a href="https://github.com/akiciemir/birdnest/issues/new?labels=bug">Report Bug</a>
    &middot;
    <a href="https://github.com/akiciemir/birdnest/issues/new?labels=enhancement">Request Feature</a>
    <br />
    English | <a href="README.tr.md">Türkçe</a>
  </p>
</div>

<details>
  <summary>Table of Contents</summary>
  <ol>
    <li><a href="#about-the-project">About The Project</a><ul><li><a href="#built-with">Built With</a></li></ul></li>
    <li><a href="#getting-started">Getting Started</a><ul><li><a href="#prerequisites">Prerequisites</a></li><li><a href="#installation">Installation</a></li></ul></li>
    <li><a href="#usage">Usage</a></li>
    <li><a href="#roadmap">Roadmap</a></li>
    <li><a href="#contributing">Contributing</a></li>
    <li><a href="#license">License</a></li>
    <li><a href="#contact">Contact</a></li>
    <li><a href="#acknowledgments">Acknowledgments</a></li>
  </ol>
</details>

<a id="about-the-project"></a>

## About The Project

![A chat in BirdNest](docs/screenshots/chat-en.png)

BirdNest is a messenger for Windows. There is no server, and it asks for no phone number or e-mail. Messages are end-to-end encrypted with Olm (the double ratchet used by Matrix, through the vodozemac library). They are stored only on the two computers, in an encrypted database (SQLCipher).

On the same network (Wi-Fi, cable or the hotspot of a phone) the two computers talk directly. Over the internet they talk through Tor, so neither side learns the IP address of the other.

* **Waiting and delivered:** a message to somebody who cannot be reached waits and goes out when both of you are online.
* **Deletion on both sides:** a message or a whole chat disappears from both computers.
* **Three kinds of account:** in a Safe account every chat also has a password of its own. A Secret account also needs Windows Hello, its messages disappear once read, and it uses only Tor.
* **Bluetooth**, if you switch it on, for contacts beside you when there is no common network.
* **Up to 4 accounts** on one computer.
* **Wipe password:** typed on the login screen, it deletes everything.
* **Recovery** with 24 words and a recovery password.
* **Tray:** with an account open, closing the window keeps BirdNest in the tray.
* **English and Turkish, light and dark.**

| A locked chat | Comparing the number |
|---|---|
| ![A locked chat](docs/screenshots/locked-en.png) | ![The short number](docs/screenshots/number-en.png) |

<a id="built-with"></a>

### Built With

[![Rust][Rust-badge]][Rust-url]
[![egui][egui-badge]][egui-url]

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="getting-started"></a>

## Getting Started

<a id="prerequisites"></a>

### Prerequisites

* Windows 10 or 11
* Only for a Secret account: Windows Hello (face, fingerprint or PIN)
* Only to build from source: Rust stable with the MSVC toolchain, and Perl for Windows such as [Strawberry Perl](https://strawberryperl.com/) (OpenSSL is built from source)

<a id="installation"></a>

### Installation

Run in PowerShell:

```powershell
irm https://raw.githubusercontent.com/akiciemir/birdnest/main/install.ps1 | iex
```

Or build it yourself:

```powershell
git clone https://github.com/akiciemir/birdnest.git
cd birdnest
.\install.ps1 -FromSource
```

The script downloads the latest release (or builds it), closes a running BirdNest, copies `birdnest.exe` to `%LOCALAPPDATA%\birdnest`, adds a Start menu shortcut and starts the program. It also downloads `tor.exe` from the Tor Project, compares its checksum and puts it beside BirdNest. With `-NoTor` it does not, and BirdNest works only on the same network. No administrator rights are needed. BirdNest does not start with Windows.

Windows may ask about the firewall. **Allow access**, otherwise others cannot find you.

To uninstall, run `uninstall.ps1`:

```powershell
irm https://raw.githubusercontent.com/akiciemir/birdnest/main/uninstall.ps1 | iex
```

Your accounts and chats stay in `%USERPROFILE%\.config\aea\.birdnest`. Delete that folder if you no longer need them. They cannot be recovered afterwards.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="usage"></a>

## Usage

### First start

1. Write the name others should see and choose **Normal**, **Safe** or **Secret**. The choice cannot be changed later. In a Normal account your password opens every chat. In a Safe account every chat also has its own password. The Secret account is described [below](#secret-account).
2. Write the 24 words on paper, then choose **I wrote it down**.
3. Choose a **recovery password**. You cannot change it later. Do not keep it on the same paper as the words.
4. Write the **check number** below the words. It shows later whether you typed the recovery password correctly.
5. Choose your **main password**. You type it every time you open BirdNest.
6. Choose a **wipe password**, then choose **Create account**.

Passwords have at least 12 characters and must differ from each other.

### Add a contact

1. Both of you choose **Add contact**. The other person appears under **People nearby**.
2. One of you chooses **Add** next to the other. A short number appears on both screens.
3. Compare the numbers side by side or on the phone. Choose **Same** only if they match, otherwise **Different**.

The comparison matters: if the numbers differ, somebody is sitting between the two computers, and nobody should be added. In a Safe or Secret account you also choose a password for the new chat.

### Add somebody far away

1. Both of you open **Add contact** and choose **Copy my code**. Send each other the codes in any other app.
2. Each of you enters the code of the other and chooses **Look for them**. Keep the screen open; it can take some minutes.
3. Compare the short number on the phone, as above.

Whoever sees the codes cannot read your messages or take the place of one of you, because the numbers would differ. Contacts you have added on the same network are reached over Tor too, once both of you have been connected with Tor switched on.

Tor is on from the start. You can switch it off under **People far away** in the settings. If Tor does not work, a message waits. BirdNest never falls back to a direct connection over the internet.

### Messages

* **Enter** sends, **Shift+Enter** starts a new line.
* **waiting** means the message has not reached the other computer yet. It goes out by itself when both of you are online. **delivered** means the other computer has saved it. It does not mean that it was read.
* Click a message to **Delete on both sides**. The chat menu has **Delete chat** and **Remove contact**. If the other person cannot be reached, the deletion waits too.

<a id="secret-account"></a>

### Secret account

* **Password and Windows Hello:** both are needed to open it. Windows decides whether it asks for face, fingerprint or PIN.
* **Read once:** a message arrives closed. When you click it, it is deleted on both computers and stays on the screen for 30 seconds, or until you leave the chat. This also holds for what you send, whatever account the other side has.
* **Chat passwords** have at least 16 characters.
* **Only Tor:** it never uses the local network or Bluetooth, not even with somebody in the same room.
* **Hidden:** nobody sees whether you are online, and you do not see it of others.
* **No screenshots:** Windows leaves the window out of screenshots and recordings.

If you reset your Windows PIN, the key in Windows Hello is lost. BirdNest then asks for the 24 words and the recovery password after your main password, and connects the account to Windows Hello again.

### Locking and the tray

With an account open, closing the window keeps BirdNest in the tray, and messages keep arriving. **Ctrl+L** locks the account. A locked BirdNest is not visible on the network and receives nothing. With no account open, closing the window quits.

In **Settings** you can change the language, the colors and your passwords, or create another account (at most 4). The login screen has a single password box: the password you type decides which account opens.

### Wipe password

Typing it on the login screen deletes everything in BirdNest on this computer without asking: all accounts, chats and keys. Nothing can be recovered. It does not delete anything on your contacts' computers.

### Recovery

On a new computer choose **I have an account** and type the 24 words and the recovery password. You get the same identity back. **Your chats and contacts do not come back**: they exist only on the old computer. Add your contacts again. Their side keeps the contact and the old chat.

### Known limits

* Bluetooth and the Secret account are new. So far they have been tried only in automatic tests, not between two computers or with a real Windows Hello. Tor has been tried over the real network, but only between two copies on one computer.
* A screenshot or a modified copy of the app defeats deletion on both sides. The protection of a Secret account against screenshots does not stop the camera of a phone.
* "Delivered" shows that the other computer was on at that moment, also for a Secret account.
* Your internet provider can see that you use Tor. Over Tor a message usually takes less than a second but can take longer, and somebody who has your code can see when your BirdNest is reachable.
* While Bluetooth is switched on in BirdNest, devices around you can see that your Bluetooth is on.
* Hiding your other accounts works on screen only. Somebody who examines the disk can see how many accounts there are from the database files.
* A wipe cannot guarantee that no old bytes remain on an SSD. Opening a leftover piece would still need the real password. A disk backup made earlier is not deleted.
* While an account is open, others on the same network can see that BirdNest runs on this computer, and its key. They cannot see your messages or your name.
* While the **Add contact** screen is open, anybody on the network sees your name and can make a number appear on your screen.
* Networks that separate devices from each other (schools, cafés, guest Wi-Fi) hide your contacts. Without firewall permission you are not found either.
* Networks that hand out only public addresses do not work.
* Both computers have to be on at the same time. No server holds a message in between.
* If the two computers use a VPN, their VPN addresses may be announced on the local network. On the local network BirdNest uses only IPv4.
* The network library (iroh) may probe addresses that a connected contact announces.
* In a Safe or Secret account, the names of your contacts and the number of new messages can be read without the chat passwords once the account is open.
* The files in the data folder belong together. If one of them is deleted or damaged, that account cannot be opened any more, not even with the 24 words. They bring back your identity, not your chats.
* When you change the main password, BirdNest cannot tell whether it resembles the wipe password. Make sure yourself that a typo cannot turn one into the other.
* **There has been no independent security audit.** Do not rely on BirdNest where your safety depends on it.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="roadmap"></a>

## Roadmap

- [x] One-to-one messages on the same network, end-to-end encrypted
- [x] Deletion on both sides
- [x] Normal, Safe and Secret accounts, up to 4
- [x] Wipe password and recovery with 24 words
- [x] English and Turkish, light and dark, tray
- [x] Contact over the internet through Tor
- [x] Bluetooth
- [ ] A direct connection over the internet, if both sides choose it
- [ ] Linux, macOS and Android

See the [open issues](https://github.com/akiciemir/birdnest/issues) for proposed features and known problems.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="contributing"></a>

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first, then:

1. Fork the Project
2. Create your Feature Branch (`git checkout -b feature/AmazingFeature`)
3. Commit your Changes (`git commit -m 'feat: add AmazingFeature'`)
4. Push to the Branch (`git push origin feature/AmazingFeature`)
5. Open a Pull Request

### Top contributors:

<a href="https://github.com/akiciemir/birdnest/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=akiciemir/birdnest" alt="contrib.rocks image" />
</a>

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="license"></a>

## License

Distributed under the GPL-3.0 License. See [`LICENSE.md`](LICENSE.md) for more information.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="contact"></a>

## Contact

Emir Akıcı - [akici.is-a.dev](https://akici.is-a.dev) - [@akiciemir](https://github.com/akiciemir)

Project Link: [https://github.com/akiciemir/birdnest](https://github.com/akiciemir/birdnest)

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<a id="acknowledgments"></a>

## Acknowledgments

* [egui](https://github.com/emilk/egui)
* [iroh](https://github.com/n0-computer/iroh)
* [vodozemac](https://github.com/matrix-org/vodozemac)
* [SQLCipher](https://www.zetetic.net/sqlcipher/)
* [Tor](https://www.torproject.org/). BirdNest is produced independently from the Tor anonymity software and carries no guarantee from The Tor Project.
* [OpenSSL](https://www.openssl.org/)
* [Argon2, by RustCrypto](https://github.com/RustCrypto/password-hashes)
* [Alegreya Sans](https://github.com/google/fonts/tree/main/ofl/alegreyasans), SIL Open Font License 1.1 (digits remapped to its own lining figures)
* [Best-README-Template](https://github.com/othneildrew/Best-README-Template)
* [Img Shields](https://shields.io)

<p align="right">(<a href="#readme-top">back to top</a>)</p>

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
