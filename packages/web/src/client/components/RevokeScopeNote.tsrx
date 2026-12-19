import { t } from "../i18n/index.mts";

/**
 * What a revocation does on the other side, stated beside the control that
 * performs it: the other device is not told and keeps what it already synced
 * (`specs/authorization.md` § "Revocation Boundary", AUTH-042).
 */
export function RevokeScopeNote() @{
  <p
    class="text-xs text-(--color-text-muted) mt-3"
    data-testid="RevokeScopeNote"
  >
    {t("people.revokeScope")}
  </p>
}
