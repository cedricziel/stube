require "json"

# Checks the entitlements a signed app actually carries, so a build whose
# signing drifted from the intended capabilities never reaches TestFlight.
module SignedEntitlements
  HOSTNAME = /\A[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+\z/i
  DOMAINS_KEY = "com.apple.developer.associated-domains".freeze
  TEAM_KEY = "com.apple.developer.team-identifier".freeze

  def self.app_link_domain(xcconfig_text)
    line = xcconfig_text.lines.map { |text| text.sub(%r{//.*}, "").strip }
                        .find { |text| text.match?(/\AAPP_LINK_DOMAIN\s*=/) }
    domain = line.to_s.split("=", 2).last.to_s.strip
    raise ArgumentError, "APP_LINK_DOMAIN is missing or not a plain hostname" unless domain.match?(HOSTNAME)

    domain
  end

  def self.identity_problems(entitlements, team_id:, bundle_id:)
    return ["entitlements are not a dictionary"] unless entitlements.is_a?(Hash)

    problems = []
    expected_id = "#{team_id}.#{bundle_id}"
    unless entitlements["application-identifier"] == expected_id
      problems << "application-identifier must be #{expected_id}"
    end
    problems << "#{TEAM_KEY} must be #{team_id}" unless entitlements[TEAM_KEY] == team_id

    problems
  end

  def self.watch_problems(info, signed, phone:, team_id:, bundle_id:)
    problems = identity_problems(signed, team_id: team_id, bundle_id: bundle_id)
    problems << "Watch bundle ID mismatch" unless info["CFBundleIdentifier"] == bundle_id
    parent = phone.fetch("CFBundleIdentifier", "")
    unless !parent.empty? && info["WKCompanionAppBundleIdentifier"] == parent
      problems << "Watch companion must reference Hub"
    end
    %w[CFBundleVersion CFBundleShortVersionString].each do |key|
      problems << "Watch #{key} must match Hub" if info[key].to_s.empty? || info[key] != phone[key]
    end
    problems
  end

  def self.problems(entitlements, team_id:, bundle_id:, domain:)
    problems = identity_problems(entitlements, team_id: team_id, bundle_id: bundle_id)
    return problems unless entitlements.is_a?(Hash)

    domains = entitlements[DOMAINS_KEY]
    %w[applinks webcredentials].each do |service|
      entry = "#{service}:#{domain}"
      unless domains.is_a?(Array) && domains.include?(entry)
        problems << "#{DOMAINS_KEY} must include #{entry}"
      end
    end
    problems
  end
end
