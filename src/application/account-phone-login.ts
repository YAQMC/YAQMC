import { useEffect, useRef, useState } from 'react';
import type { AccountSnapshot, PhoneLoginCodeResult } from '../domain/music';
import { ProviderError } from '../domain/music';
import type { AccountMusicProvider } from '../providers/music-provider';
import { useAccountStore } from './account-runtime';

const PHONE_RESEND_INTERVAL_MS = 60_000;
const PHONE_RATE_LIMIT_COOLDOWN_MS = 30_000;
const PHONE_SECURITY_URL_MAX_LENGTH = 2_048;

export type PhoneLoginFailure =
  | 'verification-code-invalid'
  | 'device-limit'
  | 'invalid-request'
  | 'rate-limited'
  | 'network'
  | 'rejected'
  | 'cancelled'
  | 'session-expired'
  | 'verification-code-expired'
  | 'captcha-required'
  | 'security-rejected'
  | 'security-cancelled'
  | 'security-unavailable'
  | 'protocol';

export interface PhoneLoginState {
  open: boolean;
  countryCode: string;
  phone: string;
  code: string;
  sending: boolean;
  verifying: boolean;
  verifyingSecurity: boolean;
  attemptId: string | null;
  expiresAtMs: number | null;
  resendAtMs: number | null;
  securityUrl: string | null;
  notice: 'code-sent' | null;
  error: PhoneLoginFailure | null;
}

export function initialPhoneLoginState(): PhoneLoginState {
  return {
    open: false,
    countryCode: '86',
    phone: '',
    code: '',
    sending: false,
    verifying: false,
    verifyingSecurity: false,
    attemptId: null,
    expiresAtMs: null,
    resendAtMs: null,
    securityUrl: null,
    notice: null,
    error: null,
  };
}

export function phoneDigits(value: string, maxLength: number): string {
  return value.replace(/\D/gu, '').slice(0, maxLength);
}

export function safePhoneSecurityUrl(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  if (
    trimmed.length === 0 ||
    trimmed.length > PHONE_SECURITY_URL_MAX_LENGTH ||
    /\s/u.test(trimmed)
  ) {
    return null;
  }
  try {
    const parsed = new URL(trimmed);
    if (
      parsed.protocol !== 'https:' ||
      parsed.hostname.length === 0 ||
      parsed.username.length > 0 ||
      parsed.password.length > 0
    ) {
      return null;
    }
    return trimmed;
  } catch {
    return null;
  }
}

function providerErrorCode(error: unknown): string | null {
  if (error instanceof ProviderError) return error.code;
  if (error && typeof error === 'object' && 'code' in error) {
    return String((error as { code: unknown }).code);
  }
  return null;
}

export function phoneLoginFailure(error: unknown): PhoneLoginFailure {
  switch (providerErrorCode(error)) {
    case 'verification-code-invalid':
      return 'verification-code-invalid';
    case 'device-limit':
      return 'device-limit';
    case 'invalid-request':
      return 'invalid-request';
    case 'rate-limited':
      return 'rate-limited';
    case 'offline':
    case 'timeout':
    case 'provider-backend-unavailable':
      return 'network';
    case 'authorization-rejected':
      return 'rejected';
    case 'cancelled':
      return 'cancelled';
    case 'authentication-expired':
      return 'session-expired';
    default:
      return 'protocol';
  }
}

export function phoneAttemptKeepsRetries(error: unknown): boolean {
  return ['verification-code-invalid', 'rate-limited', 'timeout', 'offline'].includes(
    providerErrorCode(error) ?? '',
  );
}

type PhoneLoginProvider = AccountMusicProvider &
  Required<Pick<AccountMusicProvider, 'sendPhoneLoginCode' | 'verifyPhoneLogin'>>;

export function supportsPhoneLogin(
  provider: AccountMusicProvider | null | undefined,
): provider is PhoneLoginProvider {
  return (
    provider?.id === 'qqmusic' &&
    typeof provider.sendPhoneLoginCode === 'function' &&
    typeof provider.verifyPhoneLogin === 'function'
  );
}

interface PhoneLoginInput {
  provider: AccountMusicProvider | null;
  dialogOpen: boolean;
  snapshot: AccountSnapshot;
}

export function usePhoneLogin({ provider, dialogOpen, snapshot }: PhoneLoginInput) {
  const refreshSnapshot = useAccountStore((state) => state.refreshSnapshot);
  const [phone, setPhone] = useState<PhoneLoginState>(initialPhoneLoginState);
  const [now, setNow] = useState(() => Date.now());
  const busyRef = useRef(false);
  const sessionRef = useRef(0);
  const providerRef = useRef(provider);
  const resetContextRef = useRef(
    `${provider?.id ?? ''}\0${provider?.profileId ?? ''}\0${dialogOpen}`,
  );

  useEffect(() => {
    providerRef.current = provider;
  }, [provider]);

  useEffect(() => {
    const context = `${provider?.id ?? ''}\0${provider?.profileId ?? ''}\0${dialogOpen}`;
    if (resetContextRef.current === context) return;
    resetContextRef.current = context;
    sessionRef.current += 1;
    busyRef.current = false;
    setPhone(initialPhoneLoginState());
    setNow(Date.now());
  }, [dialogOpen, provider]);

  useEffect(() => {
    if (!phone.open || snapshot.state !== 'authenticated') return;
    sessionRef.current += 1;
    busyRef.current = false;
    setPhone(initialPhoneLoginState());
    setNow(Date.now());
  }, [phone.open, snapshot.state]);

  useEffect(() => {
    if (!phone.open || !phone.attemptId || snapshot.state !== 'expired') return;
    if (snapshot.attemptId && snapshot.attemptId !== phone.attemptId) return;
    sessionRef.current += 1;
    busyRef.current = false;
    setPhone((current) => ({
      ...current,
      sending: false,
      verifying: false,
      verifyingSecurity: false,
      attemptId: null,
      expiresAtMs: null,
      code: '',
      notice: null,
      error: 'verification-code-expired',
    }));
  }, [phone.attemptId, phone.open, snapshot]);

  useEffect(() => {
    const deadline = phone.resendAtMs;
    if (deadline === null) return;
    const tick = () => {
      const current = Date.now();
      setNow(current);
      if (current >= deadline) {
        setPhone((state) =>
          state.resendAtMs === deadline ? { ...state, resendAtMs: null } : state,
        );
      }
    };
    tick();
    const timer = window.setInterval(tick, 500);
    return () => window.clearInterval(timer);
  }, [phone.resendAtMs]);

  const remainingSeconds =
    phone.resendAtMs === null ? 0 : Math.max(0, Math.ceil((phone.resendAtMs - now) / 1_000));
  const countryCode = Number.parseInt(phone.countryCode, 10);
  const validCountryCode =
    /^\d{1,3}$/u.test(phone.countryCode) && countryCode >= 1 && countryCode <= 999;
  const validPhone = validCountryCode && phone.phone.length >= 5 && phone.phone.length <= 20;
  const validCode = phone.code.length >= 4 && phone.code.length <= 8;
  const busy = phone.sending || phone.verifying || phone.verifyingSecurity;
  const canSend = !busy && validPhone && remainingSeconds === 0;
  const canVerify = !busy && phone.attemptId !== null && validCode;

  const cancelAttempt = (targetProvider: AccountMusicProvider, attemptId: string) => {
    void targetProvider
      .cancelQrLogin(attemptId)
      .catch(() => undefined)
      .finally(() => {
        void refreshSnapshot(targetProvider);
      });
  };

  const open = () => {
    sessionRef.current += 1;
    busyRef.current = false;
    setNow(Date.now());
    setPhone({ ...initialPhoneLoginState(), open: true });
  };

  const dismiss = (cancelAttemptOnClose = true) => {
    const attemptId = phone.attemptId;
    const targetProvider = providerRef.current;
    sessionRef.current += 1;
    busyRef.current = false;
    setPhone(initialPhoneLoginState());
    setNow(Date.now());
    if (cancelAttemptOnClose && attemptId && targetProvider) {
      cancelAttempt(targetProvider, attemptId);
    }
  };

  const changeNumber = () => {
    if (busyRef.current) return;
    const attemptId = phone.attemptId;
    const targetProvider = providerRef.current;
    sessionRef.current += 1;
    busyRef.current = false;
    setPhone((current) => ({
      ...initialPhoneLoginState(),
      open: true,
      countryCode: current.countryCode,
      phone: current.phone,
    }));
    if (attemptId && targetProvider) cancelAttempt(targetProvider, attemptId);
  };

  const updateCountryCode = (value: string) => {
    if (busyRef.current || phone.attemptId) return;
    const country = phoneDigits(value, 3);
    setPhone((current) => ({
      ...current,
      countryCode: country,
      securityUrl: null,
      notice: null,
      error: null,
    }));
  };

  const updatePhone = (value: string) => {
    if (busyRef.current || phone.attemptId) return;
    const normalized = phoneDigits(value, 20);
    setPhone((current) => ({
      ...current,
      phone: normalized,
      securityUrl: null,
      notice: null,
      error: null,
    }));
  };

  const updateCode = (value: string) => {
    if (busyRef.current || !phone.attemptId) return;
    const normalized = phoneDigits(value, 8);
    setPhone((current) => ({ ...current, code: normalized, error: null }));
  };

  const requestCode = async (
    targetProvider: PhoneLoginProvider,
    phoneNumber: string,
    country: number,
    requestSession: number,
    allowAutomaticSecurity: boolean,
  ): Promise<void> => {
    let shouldAutoVerify = allowAutomaticSecurity;
    while (true) {
      const result: PhoneLoginCodeResult = await targetProvider.sendPhoneLoginCode(
        phoneNumber,
        country,
      );
      if (requestSession !== sessionRef.current) {
        if (result.status === 'sent' && result.attemptId) {
          cancelAttempt(targetProvider, result.attemptId);
        }
        return;
      }
      if (result.status === 'sent') {
        if (!result.attemptId) {
          throw new ProviderError('malformed-response', 'Missing phone login attempt', false);
        }
        const attemptId = result.attemptId;
        setNow(Date.now());
        setPhone((current) => ({
          ...current,
          attemptId,
          code: '',
          expiresAtMs: result.expiresAtMs ?? null,
          resendAtMs: Date.now() + PHONE_RESEND_INTERVAL_MS,
          securityUrl: null,
          notice: 'code-sent',
          error: null,
        }));
        await refreshSnapshot(targetProvider);
        return;
      }
      if (result.status === 'captcha-required') {
        const securityUrl = safePhoneSecurityUrl(result.securityUrl);
        setPhone((current) => ({
          ...current,
          attemptId: null,
          code: '',
          expiresAtMs: null,
          resendAtMs: null,
          securityUrl,
          notice: null,
          error: 'captcha-required',
        }));
        await refreshSnapshot(targetProvider);
        if (requestSession !== sessionRef.current) return;
        if (
          securityUrl &&
          shouldAutoVerify &&
          typeof targetProvider.verifyPhoneLoginSecurity === 'function'
        ) {
          shouldAutoVerify = false;
          setPhone((current) => ({ ...current, verifyingSecurity: true }));
          let verification;
          try {
            verification = await targetProvider.verifyPhoneLoginSecurity(securityUrl);
          } catch (error) {
            if (requestSession === sessionRef.current) {
              setPhone((current) => ({
                ...current,
                verifyingSecurity: false,
                error: phoneLoginFailure(error) === 'network' ? 'network' : 'security-unavailable',
              }));
            }
            return;
          }
          if (requestSession !== sessionRef.current) return;
          setPhone((current) => ({ ...current, verifyingSecurity: false }));
          if (verification.status === 'verified') continue;
          setPhone((current) => ({
            ...current,
            error: verification.status === 'cancelled' ? 'security-cancelled' : 'security-rejected',
          }));
        }
        return;
      }
      if (result.status === 'frequency-limited') {
        setNow(Date.now());
        setPhone((current) => ({
          ...current,
          attemptId: null,
          code: '',
          expiresAtMs: null,
          resendAtMs: Date.now() + PHONE_RATE_LIMIT_COOLDOWN_MS,
          securityUrl: null,
          notice: null,
          error: 'rate-limited',
        }));
        await refreshSnapshot(targetProvider);
        return;
      }
      throw new ProviderError('malformed-response', 'Unexpected phone login response', false);
    }
  };

  const sendCode = async () => {
    if (busyRef.current || remainingSeconds > 0 || !validPhone) return;
    const targetProvider = providerRef.current;
    if (!supportsPhoneLogin(targetProvider)) return;
    const phoneNumber = phone.phone;
    const country = Number.parseInt(phone.countryCode, 10);
    const requestSession = ++sessionRef.current;
    busyRef.current = true;
    setPhone((current) => ({
      ...current,
      sending: true,
      verifying: false,
      verifyingSecurity: false,
      error: null,
      notice: null,
    }));
    try {
      await requestCode(targetProvider, phoneNumber, country, requestSession, true);
    } catch (error) {
      if (requestSession !== sessionRef.current) return;
      setPhone((current) => ({
        ...current,
        attemptId: null,
        code: '',
        expiresAtMs: null,
        securityUrl: null,
        notice: null,
        error: phoneLoginFailure(error),
      }));
      await refreshSnapshot(targetProvider);
    } finally {
      busyRef.current = false;
      if (requestSession === sessionRef.current) {
        setPhone((current) => ({
          ...current,
          sending: false,
          verifying: false,
          verifyingSecurity: false,
        }));
      }
    }
  };

  const verifySecurity = async () => {
    if (busyRef.current || !phone.securityUrl) return;
    const targetProvider = providerRef.current;
    if (!supportsPhoneLogin(targetProvider) || !targetProvider.verifyPhoneLoginSecurity) return;
    const securityUrl = phone.securityUrl;
    const phoneNumber = phone.phone;
    const country = Number.parseInt(phone.countryCode, 10);
    const requestSession = ++sessionRef.current;
    busyRef.current = true;
    setPhone((current) => ({
      ...current,
      sending: false,
      verifying: false,
      verifyingSecurity: true,
      error: null,
      notice: null,
    }));
    try {
      let verification;
      try {
        verification = await targetProvider.verifyPhoneLoginSecurity(securityUrl);
      } catch (error) {
        if (requestSession !== sessionRef.current) return;
        setPhone((current) => ({
          ...current,
          error: phoneLoginFailure(error) === 'network' ? 'network' : 'security-unavailable',
        }));
        return;
      }
      if (requestSession !== sessionRef.current) return;
      if (verification.status !== 'verified') {
        setPhone((current) => ({
          ...current,
          error: verification.status === 'cancelled' ? 'security-cancelled' : 'security-rejected',
        }));
        return;
      }
      setPhone((current) => ({ ...current, verifyingSecurity: false, sending: true }));
      try {
        await requestCode(targetProvider, phoneNumber, country, requestSession, false);
      } catch (error) {
        if (requestSession !== sessionRef.current) return;
        setPhone((current) => ({ ...current, error: phoneLoginFailure(error) }));
      }
    } finally {
      busyRef.current = false;
      if (requestSession === sessionRef.current) {
        setPhone((current) => ({
          ...current,
          sending: false,
          verifying: false,
          verifyingSecurity: false,
        }));
      }
    }
  };

  const verifyCode = async () => {
    if (busyRef.current || !phone.attemptId || !validCode) return;
    const targetProvider = providerRef.current;
    if (!supportsPhoneLogin(targetProvider)) return;
    const attemptId = phone.attemptId;
    const authCode = phone.code;
    const requestSession = ++sessionRef.current;
    busyRef.current = true;
    setPhone((current) => ({
      ...current,
      sending: false,
      verifying: true,
      verifyingSecurity: false,
      error: null,
      notice: null,
    }));
    try {
      await targetProvider.verifyPhoneLogin(attemptId, authCode);
      if (requestSession !== sessionRef.current) return;
      setPhone(initialPhoneLoginState());
      await refreshSnapshot(targetProvider);
    } catch (error) {
      if (requestSession !== sessionRef.current) return;
      const keepAttempt = phoneAttemptKeepsRetries(error);
      setPhone((current) => ({
        ...current,
        verifying: false,
        attemptId: keepAttempt ? current.attemptId : null,
        code: keepAttempt ? current.code : '',
        expiresAtMs: keepAttempt ? current.expiresAtMs : null,
        notice: null,
        error: phoneLoginFailure(error),
      }));
      if (!keepAttempt) await refreshSnapshot(targetProvider);
    } finally {
      busyRef.current = false;
      if (requestSession === sessionRef.current) {
        setPhone((current) => ({ ...current, verifying: false }));
      }
    }
  };

  return {
    phone,
    busy,
    canSend,
    canVerify,
    remainingSeconds,
    open,
    dismiss,
    changeNumber,
    updateCountryCode,
    updatePhone,
    updateCode,
    sendCode,
    verifyCode,
    verifySecurity,
  };
}
