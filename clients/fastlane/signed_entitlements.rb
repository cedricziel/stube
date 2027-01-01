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

  def self.watch_product_problems(info, signed, parent:, team_id:, bundle_id:)
    problems = identity_problems(signed, team_id: team_id, bundle_id: bundle_id)
    problems << "Watch bundle ID mismatch" unless info["CFBundleIdentifier"] == bundle_id
    unless signed.is_a?(Hash) && signed["com.apple.security.application-groups"] == ["group.dev.stube.general.watch"]
      problems << "#{bundle_id} must have the Watch App Group"
    end
    %w[CFBundleVersion CFBundleShortVersionString].each do |key|
      problems << "#{bundle_id} #{key} must match its parent" if info[key].to_s.empty? || info[key] != parent[key]
    end
    problems
  end

  def self.watch_problems(info, signed, phone:, team_id:, bundle_id:)
    problems = watch_product_problems(info, signed, parent: phone, team_id: team_id, bundle_id: bundle_id)
    parent = phone.fetch("CFBundleIdentifier", "")
    unless !parent.empty? && info["WKCompanionAppBundleIdentifier"] == parent
      problems << "Watch companion must reference Hub"
    end
    problems
  end

  def self.complication_problems(info, signed, watch:, team_id:, bundle_id:)
    problems = watch_product_problems(info, signed, parent: watch, team_id: team_id, bundle_id: bundle_id)
    extension = info["NSExtension"]
    unless extension.is_a?(Hash) && extension["NSExtensionPointIdentifier"] == "com.apple.widgetkit-extension"
      problems << "Expected a WidgetKit extension"
    end
    problems
  end

  # Whether Hub's iOS project builds the Files extension in, from its Switch.xcconfig.
  def self.files_extension?(xcconfig)
    { "YES" => true, "NO" => false }.fetch(xcconfig[/^STUBE_FILES_EXTENSION = (\w+)$/, 1])
  end

  def self.files_presence(there, wanted)
    return [] if there == wanted

    [wanted ? "Missing Hub Files extension" : "Hub must not contain the Files extension while its switch is off"]
  end

  # The extension shares one Keychain group with Hub, for its own sign-in only. Hub's tokens go
  # to Hub's first group, so that one must be Hub's own and out of the extension's reach.
  def self.files_problems(info, signed, phone:, phone_signed:, team_id:, bundle_id:)
    problems = identity_problems(signed, team_id: team_id, bundle_id: bundle_id)
    problems << "Files extension bundle ID mismatch" unless info["CFBundleIdentifier"] == bundle_id
    %w[CFBundleVersion CFBundleShortVersionString].each do |key|
      problems << "#{bundle_id} #{key} must match Hub" if info[key].to_s.empty? || info[key] != phone[key]
    end
    extension = info["NSExtension"]
    unless extension.is_a?(Hash) && extension["NSExtensionPointIdentifier"] == "com.apple.fileprovider-nonui"
      problems << "Expected a File Provider extension"
    end
    # The App Store refuses an extension that names no app group (error 90360).
    group = extension.is_a?(Hash) ? extension["NSExtensionFileProviderDocumentGroup"].to_s : ""
    unless group.start_with?("group.") && signed.is_a?(Hash) &&
           signed["com.apple.security.application-groups"] == [group]
      problems << "#{bundle_id} must have the app group its Info.plist names and no other"
    end

    shared = phone["StubeKeychainGroup"].to_s
    problems << "Hub must name the Keychain group of the Files sign-in" unless shared.start_with?("#{team_id}.")
    unless info["StubeKeychainGroup"] == shared && signed.is_a?(Hash) && signed["keychain-access-groups"] == [shared]
      problems << "#{bundle_id} must have the Keychain group of the Files sign-in and no other"
    end
    unless phone_signed["keychain-access-groups"] == ["#{team_id}.#{phone["CFBundleIdentifier"]}", shared]
      problems << "Hub must have its own Keychain group first, then that of the Files sign-in"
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
