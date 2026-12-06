/** Household roles and who may grant them (identity spec `accounts`, "Membership roles"). */
export type Role = "owner" | "admin" | "member" | "guest";

export const ROLE_LABELS: Readonly<Record<Role, string>> = {
  owner: "Owner",
  admin: "Admin",
  member: "Member",
  guest: "Guest",
};

/** The roles `caller` may grant, which are also the memberships it may change or remove. */
export function grantable(caller: string): Role[] {
  if (caller === "owner") return ["owner", "admin", "member", "guest"];
  if (caller === "admin") return ["member", "guest"];
  return [];
}

export const roleOptions = (caller: string) =>
  grantable(caller).map((value) => ({ value, label: ROLE_LABELS[value] }));
