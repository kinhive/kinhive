import { track } from "ripple";
import type {
  InviteListItem,
  TicketConstraint,
  TicketStatus,
} from "../api-contracts.mts";
import {
  DEFAULT_LINK_TTL_SECS,
  LINK_TTL_CHOICES_SECS,
  accessExpiresAt,
  defaultAccessEnd,
  inviteLifetimeLabels,
  inviteStatusKey,
  linkOutlivesAccess,
  revokeActionKey,
} from "../invite-lifetime.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";
import { RevokeScopeNote } from "./RevokeScopeNote.tsrx";

type ReuseMode = "single" | "reusable" | "limited";

/** What the create-link form asks the caller to send to the API. */
export type TicketIssueRequest = {
  linkTtlSecs: number;
  expiresAt?: string;
  constraints: TicketConstraint[];
};

/**
 * Create-link form and the list of active invites for one Space.
 *
 * Owns the form fields and turns them into a [`TicketIssueRequest`]; the
 * request, the issued token and the invite list belong to the caller, so the
 * panel never touches the API. Revoking an invite is delegated upward because
 * the caller reloads the list afterwards.
 */
export function ShareTicketsPanel({
  invites,
  revokingInviteId,
  issuing,
  ticket,
  onIssue,
  onRevokeInvite,
}: {
  invites: Reactive<InviteListItem[]>;
  revokingInviteId: Reactive<string | null>;
  issuing: Reactive<boolean>;
  ticket: Reactive<string>;
  onIssue: (request: TicketIssueRequest) => void;
  onRevokeInvite: (entitlementId: string) => void;
}) @{
  const reuseMode = track<ReuseMode>("single");
  const maxUses = track(5);
  const linkTtlSecs = track(DEFAULT_LINK_TTL_SECS);
  const noAccessTerm = track(false);
  const accessEnd = track(defaultAccessEnd());

  function accessDeadlineLocal(): string | null {
    return noAccessTerm.value ? null : accessEnd.value;
  }

  function buildConstraints(): TicketConstraint[] {
    const constraints: TicketConstraint[] = [];

    if (reuseMode.value === "single") {
      constraints.push({ type: "max_uses", max: 1 });
    } else if (reuseMode.value === "limited") {
      constraints.push({ type: "max_uses", max: Math.max(2, maxUses.value) });
    }

    const deadline = accessDeadlineLocal();
    if (deadline) {
      const durationSecs = Math.max(
        1,
        Math.floor((new Date(deadline).getTime() - Date.now()) / 1000),
      );
      constraints.push({ type: "expires_after", durationSecs });
    }

    return constraints;
  }

  function linkTooLong(): boolean {
    return linkOutlivesAccess(
      Date.now(),
      linkTtlSecs.value,
      accessDeadlineLocal(),
    );
  }

  function inviteStatusClass(status: TicketStatus): string {
    switch (status) {
      case "pending":
        return "bg-(--color-success-bg) text-(--color-success) border-(--color-success-border)";
      case "claimed":
        return "bg-(--color-secondary-bg) text-(--color-text-nav) border-(--color-border-strong)";
      default:
        return "bg-(--color-danger-bg) text-(--color-danger) border-(--color-danger-border)";
    }
  }

  function inviteDetailLine(invite: InviteListItem): string {
    const labels = inviteLifetimeLabels(invite);
    const parts: string[] = [];
    if (labels.link) {
      parts.push(tf("details.inviteLinkExpires", { date: labels.link }));
    }
    if (labels.access) {
      parts.push(tf("details.inviteAccessExpires", { date: labels.access }));
    }
    return parts.join(" · ");
  }

  function revokeActionLabel(invite: InviteListItem): string {
    const key = revokeActionKey(invite.status, invite.bound);
    return key ? t(key) : "";
  }

  function constraintBadges(): string[] {
    const linkEnd = new Date(Date.now() + linkTtlSecs.value * 1000);
    const badges = [
      reuseMode.value === "single"
        ? t("reuse.single")
        : reuseMode.value === "limited"
          ? tf("details.badgeUsesMax", { count: Math.max(2, maxUses.value) })
          : t("reuse.reusable"),
      tf("details.badgeLinkExpires", { date: linkEnd.toLocaleString() }),
    ];

    badges.push(
      noAccessTerm.value || !accessEnd.value
        ? t("details.badgeNoAccessTerm")
        : tf("details.badgeAccessExpires", {
            date: new Date(accessEnd.value).toLocaleString(),
          }),
    );

    return badges;
  }

  function issue() {
    if (read(issuing) || linkTooLong()) return;
    onIssue({
      linkTtlSecs: linkTtlSecs.value,
      expiresAt: accessExpiresAt(accessDeadlineLocal()),
      constraints: buildConstraints(),
    });
  }

  <div class="space-y-6">
    <div>
      <div class="mb-3">
        <div class="text-(--color-text-secondary) mb-1 font-semibold">
          {t("details.createLink")}
        </div>
        <p class="text-xs text-(--color-text-muted)">
          {t("details.createLinkIntro")}
        </p>
      </div>
      <div class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4 space-y-4">
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <label class="space-y-1">
            <span class="field-label">{t("details.reuse")}</span>
            <select
              class="field-input"
              value={reuseMode.value}
              onInput={(e) => {
                reuseMode.value = (e.target as HTMLSelectElement)
                  .value as ReuseMode;
              }}
              disabled={read(issuing)}
            >
              <option value="single">{t("reuse.single")}</option>
              <option value="reusable">{t("reuse.reusable")}</option>
              <option value="limited">{t("reuse.limited")}</option>
            </select>
          </label>
          @if (reuseMode.value === "limited") {
            <label class="space-y-1">
              <span class="field-label">{t("details.useLimit")}</span>
              <input
                class="field-input"
                type="number"
                min="2"
                max="10000"
                value={String(maxUses.value)}
                onInput={(e) => {
                  maxUses.value =
                    Number((e.target as HTMLInputElement).value) || 5;
                }}
                disabled={read(issuing)}
              />
            </label>
          }
          <label class="space-y-1">
            <span class="field-label">{t("details.linkLifetime")}</span>
            <select
              class="field-input"
              value={String(linkTtlSecs.value)}
              onInput={(e) => {
                linkTtlSecs.value = Number(
                  (e.target as HTMLSelectElement).value,
                );
              }}
              disabled={read(issuing)}
            >
              @for (const ttl of LINK_TTL_CHOICES_SECS; key ttl) {
                <option value={String(ttl)}>
                  {tf("details.linkTtlHours", { count: ttl / 3600 })}
                </option>
              }
            </select>
          </label>
        </div>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-3 items-end">
          <label class="flex items-center gap-2 text-sm text-(--color-text-primary)">
            <input
              type="checkbox"
              checked={noAccessTerm.value}
              onInput={(e) => {
                noAccessTerm.value = (e.target as HTMLInputElement).checked;
              }}
              disabled={read(issuing)}
            />
            <span>{t("details.noAccessTerm")}</span>
          </label>
          @if (!noAccessTerm.value) {
            <label class="block space-y-1 max-w-xs">
              <span class="field-label">{t("details.accessLifetime")}</span>
              <input
                class="field-input"
                type="datetime-local"
                step="60"
                value={accessEnd.value}
                onInput={(e) => {
                  accessEnd.value = (e.target as HTMLInputElement).value;
                }}
                disabled={read(issuing)}
              />
            </label>
          }
        </div>

        @if (linkTooLong()) {
          <p class="text-xs text-(--color-danger)">
            {t("details.linkOutlivesAccess")}
          </p>
        }

        <div class="flex flex-wrap gap-2">
          @for (const badge of constraintBadges(); key badge) {
            <span class="px-2.5 py-1 rounded-full border border-(--color-border-strong) bg-(--color-surface-muted) text-xs font-semibold text-(--color-text-nav)">
              {badge}
            </span>
          }
        </div>

        <div class="flex flex-col md:flex-row gap-3 md:items-end">
          <button
            class="action-secondary md:w-auto"
            onClick={issue}
            disabled={read(issuing) || linkTooLong()}
          >
            {read(issuing)
              ? t("details.creatingLink")
              : t("details.createLinkButton")}
          </button>
          <textarea
            class="block w-full min-h-24 px-3 py-2 border border-(--color-border-input) rounded-lg leading-5 bg-(--color-surface-muted) text-(--color-text-muted) placeholder-(--color-text-secondary) focus:outline-none focus:border-(--color-accent-focus) focus:ring-1 focus:ring-(--color-accent-ring) text-xs font-mono"
            readonly
            value={read(ticket)}
            placeholder={t("details.linkPlaceholder")}
          />
        </div>
      </div>
    </div>

    <div>
      <div class="mb-3">
        <div class="text-(--color-text-secondary) mb-1 font-semibold">
          {t("details.invites")}
        </div>
      </div>
      <div class="bg-(--color-modal-inset) border border-(--color-modal-divider) rounded-xl p-4">
        @if (read(invites).length === 0) {
          <p class="text-sm text-(--color-text-muted)">
            {t("details.noInvites")}
          </p>
        } @else {
          <>
            <ul class="space-y-2">
              @for (const invite of read(invites); key invite.entitlementId) {
                <li class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2 border-b border-(--color-modal-divider) last:border-0 pb-2 last:pb-0">
                  <div class="min-w-0">
                    <p class="flex items-center gap-2 text-sm font-medium text-(--color-text-heading)">
                      <span
                        class={`shrink-0 px-2 py-0.5 rounded text-[10px] font-bold border ${inviteStatusClass(
                          invite.status,
                        )}`}
                      >
                        {t(inviteStatusKey(invite.status))}
                      </span>
                      <span class="text-xs text-(--color-text-muted)">
                        {tf("details.inviteCreated", {
                          date: new Date(invite.createdAt).toLocaleString(),
                        })}
                      </span>
                    </p>
                    <p class="text-xs text-(--color-text-muted) mt-1">
                      {inviteDetailLine(invite)}
                    </p>
                  </div>
                  @if (revokeActionKey(invite.status, invite.bound)) {
                    <button
                      class="action-danger disabled:opacity-50"
                      onClick={() => onRevokeInvite(invite.entitlementId)}
                      disabled={read(revokingInviteId) === invite.entitlementId}
                    >
                      {revokeActionLabel(invite)}
                    </button>
                  }
                </li>
              }
            </ul>
            @if (
              read(invites).some((invite) =>
                revokeActionKey(invite.status, invite.bound),
              )
            ) {
              <RevokeScopeNote />
            }
          </>
        }
      </div>
    </div>
  </div>
}
