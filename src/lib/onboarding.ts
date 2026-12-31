export const ONBOARDING_DISMISSED_KEY = "farhop:onboarding-dismissed";

export function isOnboardingDismissed(): boolean {
  try {
    return window.localStorage.getItem(ONBOARDING_DISMISSED_KEY) === "true";
  } catch {
    return false;
  }
}

export function persistOnboardingDismissed(): void {
  try {
    window.localStorage.setItem(ONBOARDING_DISMISSED_KEY, "true");
  } catch {
    // Ignore storage failures. Callers still hide the card in memory.
  }
}
