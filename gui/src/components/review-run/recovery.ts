// What a failed review's message suggests doing next. Presentation only: the
// run page offers model settings beside a failure that names sign-in, an API
// key, or a usage limit, and leaves every other failure to its step.

const MODEL_SETTINGS_CAUSE =
  /\b(sign(?:ed)?[- ]?in|log(?:ged)?[- ]?in|logged out|authenticat\w*|unauthori[sz]ed|api key|credentials?|quota|usage limit|rate limit|credit balance|billing|401|403|429)\b/i;

/** Whether a failure looks like a sign-in, API key or usage-limit problem. */
export function failureNeedsModelSettings(message: string | undefined) {
  return Boolean(message && MODEL_SETTINGS_CAUSE.test(message));
}
