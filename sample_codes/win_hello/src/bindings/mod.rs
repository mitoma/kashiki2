windows_core::link!("user32.dll" "system" fn FindWindowA(lpclassname : windows_core::PCSTR, lpwindowname : windows_core::PCSTR) -> HWND);
windows_core::link!("user32.dll" "system" fn SetForegroundWindow(hwnd : HWND) -> windows_core::BOOL);
windows_core::imp::define_interface!(
    AttestationChallengeHandler,
    AttestationChallengeHandler_Vtbl,
    0xf6ae35b0_d805_587d_944f_a09bd032acf5
);
impl windows_core::RuntimeType for AttestationChallengeHandler {
    const SIGNATURE: windows_core::imp::ConstBuffer =
        windows_core::imp::ConstBuffer::for_interface::<Self>();
}
impl AttestationChallengeHandler {
    pub fn new<F: Fn(windows_core::Ref<IBuffer>) + Send + Sync + 'static>(invoke: F) -> Self {
        let com = windows_core::imp::DelegateBox::<Self, F>::new(
            &AttestationChallengeHandlerBox::<F>::VTABLE,
            invoke,
        );
        unsafe { core::mem::transmute(windows_core::imp::box_new(com)) }
    }
}
#[repr(C)]
pub struct AttestationChallengeHandler_Vtbl {
    base__: windows_core::IUnknown_Vtbl,
    Invoke: unsafe extern "system" fn(
        this: *mut core::ffi::c_void,
        challenge: *mut core::ffi::c_void,
        result__: *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
struct AttestationChallengeHandlerBox<F: Fn(windows_core::Ref<IBuffer>) + Send + Sync + 'static>(
    core::marker::PhantomData<(fn() -> F,)>,
);
impl<F: Fn(windows_core::Ref<IBuffer>) + Send + Sync + 'static> AttestationChallengeHandlerBox<F> {
    const VTABLE: AttestationChallengeHandler_Vtbl = AttestationChallengeHandler_Vtbl {
        base__: windows_core::IUnknown_Vtbl {
            QueryInterface:
                windows_core::imp::DelegateBox::<AttestationChallengeHandler, F>::QueryInterface,
            AddRef: windows_core::imp::DelegateBox::<AttestationChallengeHandler, F>::AddRef,
            Release: windows_core::imp::DelegateBox::<AttestationChallengeHandler, F>::Release,
        },
        Invoke: Self::Invoke,
    };
    unsafe extern "system" fn Invoke(
        this: *mut core::ffi::c_void,
        challenge: *mut core::ffi::c_void,
        result__: *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT {
        unsafe {
            let this = &*(this as *mut *mut core::ffi::c_void
                as *mut windows_core::imp::DelegateBox<AttestationChallengeHandler, F>);
            (this.invoke)(core::mem::transmute_copy(&challenge));
            windows_core::HRESULT(0)
        }
    }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ChallengeResponseKind(pub i32);
impl ChallengeResponseKind {
    pub const VirtualizationBasedSecurityEnclave: Self = Self(0);
}
impl windows_core::imp::TypeKind for ChallengeResponseKind {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for ChallengeResponseKind {
    const SIGNATURE: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"enum(Windows.Security.Credentials.ChallengeResponseKind;i4)",
    );
    const NAME: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"Windows.Security.Credentials.ChallengeResponseKind",
    );
}
pub type HWND = *mut HWND__;
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HWND__ {
    pub unused: i32,
}
windows_core::imp::define_winrt_interface!(
    IBuffer,
    IBuffer_Vtbl,
    0x905a0fe0_bc53_11df_8c49_001e4fc686da
);
windows_core::imp::interface_hierarchy!(
    IBuffer,
    windows_core::IUnknown,
    windows_core::IInspectable
);
#[repr(C)]
pub struct IBuffer_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
}
pub type IID = windows_core::GUID;
windows_core::imp::define_winrt_interface!(
    IKeyCredential,
    IKeyCredential_Vtbl,
    0x9585ef8d_457b_4847_b11a_fa960bbdb138
);
#[repr(C)]
pub struct IKeyCredential_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
}
windows_core::imp::define_winrt_interface!(
    IKeyCredentialCacheConfiguration,
    IKeyCredentialCacheConfiguration_Vtbl,
    0x438bd21a_61ff_5468_95a6_b1d5216e458d
);
#[repr(C)]
pub struct IKeyCredentialCacheConfiguration_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
}
windows_core::imp::define_winrt_interface!(
    IKeyCredentialCacheConfigurationFactory,
    IKeyCredentialCacheConfigurationFactory_Vtbl,
    0x9948c31b_c827_5b58_9442_40acd8ab1e7d
);
windows_core::imp::interface_hierarchy!(
    IKeyCredentialCacheConfigurationFactory,
    windows_core::IUnknown,
    windows_core::IInspectable
);
impl IKeyCredentialCacheConfigurationFactory {
    pub fn CreateInstance(
        &self,
        cacheoption: KeyCredentialCacheOption,
        timeout: windows_time::TimeSpan,
        usagecount: u32,
    ) -> windows_core::Result<KeyCredentialCacheConfiguration> {
        unsafe {
            let mut result__ = core::mem::zeroed();
            (windows_core::Interface::vtable(self).CreateInstance)(
                windows_core::Interface::as_raw(self),
                cacheoption,
                timeout,
                usagecount,
                &mut result__,
            )
            .and_then(|| windows_core::imp::from_abi(result__))
        }
    }
}
#[repr(C)]
pub struct IKeyCredentialCacheConfigurationFactory_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub CreateInstance: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        KeyCredentialCacheOption,
        windows_time::TimeSpan,
        u32,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
windows_core::imp::define_winrt_interface!(
    IKeyCredentialManagerCreateWithWindowStatics,
    IKeyCredentialManagerCreateWithWindowStatics_Vtbl,
    0x30b1b9c9_61ef_43e8_88ac_cc433b38d1a6
);
#[repr(C)]
pub struct IKeyCredentialManagerCreateWithWindowStatics_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub RequestCreateForWindowAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        WindowId,
        *mut core::ffi::c_void,
        KeyCredentialCreationOption,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
windows_core::imp::define_winrt_interface!(
    IKeyCredentialManagerStatics,
    IKeyCredentialManagerStatics_Vtbl,
    0x6aac468b_0ef1_4ce0_8290_4106da6a63b5
);
#[repr(C)]
pub struct IKeyCredentialManagerStatics_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub IsSupportedAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub RenewAttestationAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub RequestCreateAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        KeyCredentialCreationOption,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub OpenAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub DeleteAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
windows_core::imp::define_winrt_interface!(
    IKeyCredentialManagerStatics2,
    IKeyCredentialManagerStatics2_Vtbl,
    0x6439895d_68c5_521b_9dc4_7c199794f0d8
);
#[repr(C)]
pub struct IKeyCredentialManagerStatics2_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub RequestCreateAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        KeyCredentialCreationOption,
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        WindowId,
        ChallengeResponseKind,
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub OpenAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        ChallengeResponseKind,
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub GetSecureId: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
windows_core::imp::define_winrt_interface!(
    IKeyCredentialRetrievalResult,
    IKeyCredentialRetrievalResult_Vtbl,
    0x58cd7703_8d87_4249_9b58_f6598cc9644e
);
impl IKeyCredentialRetrievalResult {
    pub fn Credential(&self) -> windows_core::Result<KeyCredential> {
        unsafe {
            let mut result__ = core::mem::zeroed();
            (windows_core::Interface::vtable(self).Credential)(
                windows_core::Interface::as_raw(self),
                &mut result__,
            )
            .and_then(|| windows_core::imp::from_abi(result__))
        }
    }
    pub fn Status(&self) -> windows_core::Result<KeyCredentialStatus> {
        unsafe {
            let mut result__ = core::mem::zeroed();
            (windows_core::Interface::vtable(self).Status)(
                windows_core::Interface::as_raw(self),
                &mut result__,
            )
            .map(|| result__)
        }
    }
}
#[repr(C)]
pub struct IKeyCredentialRetrievalResult_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub Credential: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub Status: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut KeyCredentialStatus,
    ) -> windows_core::HRESULT,
}
windows_core::imp::define_interface!(
    IUserConsentVerifierInterop,
    IUserConsentVerifierInterop_Vtbl,
    0x39e050c3_4e74_441a_8dc0_b81104df949c,
    inspectable
);
windows_core::imp::interface_hierarchy!(
    IUserConsentVerifierInterop,
    windows_core::IUnknown,
    windows_core::IInspectable
);
impl IUserConsentVerifierInterop {
    pub unsafe fn RequestVerificationForWindowAsync<T>(
        &self,
        appwindow: HWND,
        message: &windows_core::HSTRING,
    ) -> windows_core::Result<T>
    where
        T: windows_core::Interface,
    {
        let mut result__ = core::ptr::null_mut();
        unsafe {
            (windows_core::Interface::vtable(self).RequestVerificationForWindowAsync)(
                windows_core::Interface::as_raw(self),
                appwindow,
                core::mem::transmute_copy(message),
                &T::IID,
                &mut result__,
            )
            .and_then(|| windows_core::imp::from_abi(result__))
        }
    }
}
#[repr(C)]
pub struct IUserConsentVerifierInterop_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub RequestVerificationForWindowAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        HWND,
        *mut core::ffi::c_void,
        *const IID,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
windows_core::imp::define_winrt_interface!(
    IUserConsentVerifierStatics,
    IUserConsentVerifierStatics_Vtbl,
    0xaf4f3f91_564c_4ddc_b8b5_973447627c65
);
#[repr(C)]
pub struct IUserConsentVerifierStatics_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub CheckAvailabilityAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
    pub RequestVerificationAsync: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyCredential(windows_core::IUnknown);
windows_core::imp::interface_hierarchy!(
    KeyCredential,
    windows_core::IUnknown,
    windows_core::IInspectable
);
impl windows_core::RuntimeType for KeyCredential {
    const SIGNATURE: windows_core::imp::ConstBuffer =
        windows_core::imp::ConstBuffer::for_class::<Self, IKeyCredential>();
}
unsafe impl windows_core::Interface for KeyCredential {
    type Vtable = <IKeyCredential as windows_core::Interface>::Vtable;
    const IID: windows_core::GUID = <IKeyCredential as windows_core::Interface>::IID;
    const INSPECTABLE: bool = true;
}
impl core::ops::Deref for KeyCredential {
    type Target = IKeyCredential;
    fn deref(&self) -> &Self::Target {
        unsafe { core::mem::transmute(self) }
    }
}
impl windows_core::RuntimeName for KeyCredential {
    const NAME: &'static str = "Windows.Security.Credentials.KeyCredential";
}
unsafe impl Send for KeyCredential {}
unsafe impl Sync for KeyCredential {}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyCredentialCacheConfiguration(windows_core::IUnknown);
windows_core::imp::interface_hierarchy!(
    KeyCredentialCacheConfiguration,
    windows_core::IUnknown,
    windows_core::IInspectable
);
impl windows_core::RuntimeType for KeyCredentialCacheConfiguration {
    const SIGNATURE: windows_core::imp::ConstBuffer =
        windows_core::imp::ConstBuffer::for_class::<Self, IKeyCredentialCacheConfiguration>();
}
unsafe impl windows_core::Interface for KeyCredentialCacheConfiguration {
    type Vtable = <IKeyCredentialCacheConfiguration as windows_core::Interface>::Vtable;
    const IID: windows_core::GUID =
        <IKeyCredentialCacheConfiguration as windows_core::Interface>::IID;
    const INSPECTABLE: bool = true;
}
impl core::ops::Deref for KeyCredentialCacheConfiguration {
    type Target = IKeyCredentialCacheConfiguration;
    fn deref(&self) -> &Self::Target {
        unsafe { core::mem::transmute(self) }
    }
}
impl windows_core::RuntimeName for KeyCredentialCacheConfiguration {
    const NAME: &'static str = "Windows.Security.Credentials.KeyCredentialCacheConfiguration";
}
unsafe impl Send for KeyCredentialCacheConfiguration {}
unsafe impl Sync for KeyCredentialCacheConfiguration {}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyCredentialCacheOption(pub i32);
impl KeyCredentialCacheOption {
    pub const NoCache: Self = Self(0);
    pub const CacheWhenUnlocked: Self = Self(1);
}
impl windows_core::imp::TypeKind for KeyCredentialCacheOption {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for KeyCredentialCacheOption {
    const SIGNATURE: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"enum(Windows.Security.Credentials.KeyCredentialCacheOption;i4)",
    );
    const NAME: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"Windows.Security.Credentials.KeyCredentialCacheOption",
    );
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyCredentialCreationOption(pub i32);
impl KeyCredentialCreationOption {
    pub const ReplaceExisting: Self = Self(0);
    pub const FailIfExists: Self = Self(1);
}
impl windows_core::imp::TypeKind for KeyCredentialCreationOption {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for KeyCredentialCreationOption {
    const SIGNATURE: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"enum(Windows.Security.Credentials.KeyCredentialCreationOption;i4)",
    );
    const NAME: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"Windows.Security.Credentials.KeyCredentialCreationOption",
    );
}
pub struct KeyCredentialManager;
impl KeyCredentialManager {
    pub fn RequestCreateAsync(
        name: &str,
        option: KeyCredentialCreationOption,
    ) -> windows_core::Result<windows_future::IAsyncOperation<KeyCredentialRetrievalResult>> {
        Self::IKeyCredentialManagerStatics(|this| unsafe {
            let mut result__ = core::mem::zeroed();
            (windows_core::Interface::vtable(this).RequestCreateAsync)(
                windows_core::Interface::as_raw(this),
                core::mem::transmute_copy(&windows_core::HSTRING::from(name)),
                option,
                &mut result__,
            )
            .and_then(|| windows_core::imp::from_abi(result__))
        })
    }
    fn IKeyCredentialManagerStatics<
        R,
        F: FnOnce(&IKeyCredentialManagerStatics) -> windows_core::Result<R>,
    >(
        callback: F,
    ) -> windows_core::Result<R> {
        static SHARED: windows_core::imp::FactoryCache<
            KeyCredentialManager,
            IKeyCredentialManagerStatics,
        > = windows_core::imp::FactoryCache::new();
        SHARED.call(callback)
    }
}
impl windows_core::RuntimeName for KeyCredentialManager {
    const NAME: &'static str = "Windows.Security.Credentials.KeyCredentialManager";
}
#[repr(transparent)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyCredentialRetrievalResult(windows_core::IUnknown);
windows_core::imp::interface_hierarchy!(
    KeyCredentialRetrievalResult,
    windows_core::IUnknown,
    windows_core::IInspectable
);
impl windows_core::RuntimeType for KeyCredentialRetrievalResult {
    const SIGNATURE: windows_core::imp::ConstBuffer =
        windows_core::imp::ConstBuffer::for_class::<Self, IKeyCredentialRetrievalResult>();
}
unsafe impl windows_core::Interface for KeyCredentialRetrievalResult {
    type Vtable = <IKeyCredentialRetrievalResult as windows_core::Interface>::Vtable;
    const IID: windows_core::GUID = <IKeyCredentialRetrievalResult as windows_core::Interface>::IID;
    const INSPECTABLE: bool = true;
}
impl core::ops::Deref for KeyCredentialRetrievalResult {
    type Target = IKeyCredentialRetrievalResult;
    fn deref(&self) -> &Self::Target {
        unsafe { core::mem::transmute(self) }
    }
}
impl windows_core::RuntimeName for KeyCredentialRetrievalResult {
    const NAME: &'static str = "Windows.Security.Credentials.KeyCredentialRetrievalResult";
}
unsafe impl Send for KeyCredentialRetrievalResult {}
unsafe impl Sync for KeyCredentialRetrievalResult {}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyCredentialStatus(pub i32);
impl KeyCredentialStatus {
    pub const Success: Self = Self(0);
    pub const UnknownError: Self = Self(1);
    pub const NotFound: Self = Self(2);
    pub const UserCanceled: Self = Self(3);
    pub const UserPrefersPassword: Self = Self(4);
    pub const CredentialAlreadyExists: Self = Self(5);
    pub const SecurityDeviceLocked: Self = Self(6);
    pub const AlgorithmNotSupported: Self = Self(7);
}
impl windows_core::imp::TypeKind for KeyCredentialStatus {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for KeyCredentialStatus {
    const SIGNATURE: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"enum(Windows.Security.Credentials.KeyCredentialStatus;i4)",
    );
    const NAME: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"Windows.Security.Credentials.KeyCredentialStatus",
    );
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UserConsentVerificationResult(pub i32);
impl UserConsentVerificationResult {
    pub const Verified: Self = Self(0);
    pub const DeviceNotPresent: Self = Self(1);
    pub const NotConfiguredForUser: Self = Self(2);
    pub const DisabledByPolicy: Self = Self(3);
    pub const DeviceBusy: Self = Self(4);
    pub const RetriesExhausted: Self = Self(5);
    pub const Canceled: Self = Self(6);
}
impl windows_core::imp::TypeKind for UserConsentVerificationResult {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for UserConsentVerificationResult {
    const SIGNATURE: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"enum(Windows.Security.Credentials.UI.UserConsentVerificationResult;i4)",
    );
    const NAME: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"Windows.Security.Credentials.UI.UserConsentVerificationResult",
    );
}
pub struct UserConsentVerifier;
impl UserConsentVerifier {
    pub fn CheckAvailabilityAsync()
    -> windows_core::Result<windows_future::IAsyncOperation<UserConsentVerifierAvailability>> {
        Self::IUserConsentVerifierStatics(|this| unsafe {
            let mut result__ = core::mem::zeroed();
            (windows_core::Interface::vtable(this).CheckAvailabilityAsync)(
                windows_core::Interface::as_raw(this),
                &mut result__,
            )
            .and_then(|| windows_core::imp::from_abi(result__))
        })
    }
    pub fn RequestVerificationAsync(
        message: &str,
    ) -> windows_core::Result<windows_future::IAsyncOperation<UserConsentVerificationResult>> {
        Self::IUserConsentVerifierStatics(|this| unsafe {
            let mut result__ = core::mem::zeroed();
            (windows_core::Interface::vtable(this).RequestVerificationAsync)(
                windows_core::Interface::as_raw(this),
                core::mem::transmute_copy(&windows_core::HSTRING::from(message)),
                &mut result__,
            )
            .and_then(|| windows_core::imp::from_abi(result__))
        })
    }
    fn IUserConsentVerifierStatics<
        R,
        F: FnOnce(&IUserConsentVerifierStatics) -> windows_core::Result<R>,
    >(
        callback: F,
    ) -> windows_core::Result<R> {
        static SHARED: windows_core::imp::FactoryCache<
            UserConsentVerifier,
            IUserConsentVerifierStatics,
        > = windows_core::imp::FactoryCache::new();
        SHARED.call(callback)
    }
}
impl windows_core::RuntimeName for UserConsentVerifier {
    const NAME: &'static str = "Windows.Security.Credentials.UI.UserConsentVerifier";
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UserConsentVerifierAvailability(pub i32);
impl UserConsentVerifierAvailability {
    pub const Available: Self = Self(0);
    pub const DeviceNotPresent: Self = Self(1);
    pub const NotConfiguredForUser: Self = Self(2);
    pub const DisabledByPolicy: Self = Self(3);
    pub const DeviceBusy: Self = Self(4);
}
impl windows_core::imp::TypeKind for UserConsentVerifierAvailability {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for UserConsentVerifierAvailability {
    const SIGNATURE: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"enum(Windows.Security.Credentials.UI.UserConsentVerifierAvailability;i4)",
    );
    const NAME: windows_core::imp::ConstBuffer = windows_core::imp::ConstBuffer::from_slice(
        b"Windows.Security.Credentials.UI.UserConsentVerifierAvailability",
    );
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WindowId {
    pub value: u64,
}
impl windows_core::imp::TypeKind for WindowId {
    type TypeKind = windows_core::imp::CopyType;
}
impl windows_core::RuntimeType for WindowId {
    const SIGNATURE: windows_core::imp::ConstBuffer =
        windows_core::imp::ConstBuffer::from_slice(b"struct(Windows.UI.WindowId;u8)");
    const NAME: windows_core::imp::ConstBuffer =
        windows_core::imp::ConstBuffer::from_slice(b"Windows.UI.WindowId");
}
