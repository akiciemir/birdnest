use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use windows::Security::Credentials::{
    KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialRetrievalResult,
    KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::core::{Array, HSTRING};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
use windows_sys::w;
use zeroize::{Zeroize, Zeroizing};

use super::{Hello, HelloError};

/// The real one. Windows decides whether face, fingerprint or PIN is asked for.
pub struct WindowsHello;

impl From<windows::core::Error> for HelloError {
    fn from(_: windows::core::Error) -> Self {
        HelloError::Unavailable
    }
}

impl Hello for WindowsHello {
    fn is_ready(&self) -> bool {
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|ready| ready.join())
            .unwrap_or(false)
    }

    fn create(&self, name: &str) -> Result<(), HelloError> {
        let _front = InFront::keep();
        let option = KeyCredentialCreationOption::FailIfExists;
        let made = KeyCredentialManager::RequestCreateAsync(&HSTRING::from(name), option)?;
        opened(&made.join()?)
    }

    fn sign(&self, name: &str, question: &[u8]) -> Result<Zeroizing<Vec<u8>>, HelloError> {
        let found = KeyCredentialManager::OpenAsync(&HSTRING::from(name))?.join()?;
        opened(&found)?;
        let question = CryptographicBuffer::CreateFromByteArray(question)?;
        let _front = InFront::keep();
        let signed = found.Credential()?.RequestSignAsync(&question)?.join()?;
        success(signed.Status()?)?;
        let mut answer = Array::new();
        CryptographicBuffer::CopyToByteArray(&signed.Result()?, &mut answer)?;
        let signature = Zeroizing::new(answer.to_vec());
        answer.zeroize();
        Ok(signature)
    }

    fn forget(&self, name: &str) {
        let forgotten = KeyCredentialManager::DeleteAsync(&HSTRING::from(name));
        let _ = forgotten.and_then(|done| done.join());
    }
}

fn opened(result: &KeyCredentialRetrievalResult) -> Result<(), HelloError> {
    success(result.Status()?)
}

fn success(status: KeyCredentialStatus) -> Result<(), HelloError> {
    match status {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::NotFound => Err(HelloError::Gone),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(HelloError::Refused)
        }
        _ => Err(HelloError::Unavailable),
    }
}

/// Windows opens its window behind ours when a program without a package asks.
struct InFront(Arc<AtomicBool>);

impl InFront {
    fn keep() -> InFront {
        let open = Arc::new(AtomicBool::new(true));
        let still = open.clone();
        thread::spawn(move || {
            while still.load(Ordering::Relaxed) {
                // SAFETY: the name is a static, terminated string; a window that is gone
                // only makes the call fail.
                unsafe {
                    let window = FindWindowW(w!("Credential Dialog Xaml Host"), std::ptr::null());
                    if !window.is_null() {
                        SetForegroundWindow(window);
                        return;
                    }
                }
                thread::sleep(Duration::from_millis(200));
            }
        });
        InFront(open)
    }
}

impl Drop for InFront {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}
