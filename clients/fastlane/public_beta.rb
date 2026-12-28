# What a release tells TestFlight about the public beta. Kept apart from the Fastfile so
# it can be tested without Fastlane or App Store Connect.
module PublicBeta
  GROUP = "Public beta".freeze
  RELEASES = "https://github.com/cedricziel/stube/releases".freeze
  INTERNAL = { distribute_external: false, submit_beta_review: false }.freeze

  # Apple needs all of these before it reviews a build for external testers.
  REVIEW_DETAILS = {
    "REVIEW_CONTACT_FIRST_NAME" => :contactFirstName,
    "REVIEW_CONTACT_LAST_NAME" => :contactLastName,
    "REVIEW_CONTACT_PHONE" => :contactPhone,
    "REVIEW_CONTACT_EMAIL" => :contactEmail,
    "REVIEW_DEMO_USERNAME" => :demoAccountName,
    "REVIEW_DEMO_PASSWORD" => :demoAccountPassword,
    "REVIEW_NOTES" => :notes,
  }.freeze
  FEEDBACK_EMAIL = "BETA_FEEDBACK_EMAIL".freeze
  PLATFORMS = { "ios" => "IOS", "osx" => "MAC_OS" }.freeze

  def self.missing(env)
    [FEEDBACK_EMAIL, *REVIEW_DETAILS.keys].select { |name| env[name].to_s.strip.empty? }
  end

  def self.review_attributes(env)
    REVIEW_DETAILS.to_h { |name, key| [key, env.fetch(name).strip] }.merge(demoAccountRequired: true)
  end

  # Holds no review detail: Fastlane prints these options into a public log, in a table whose
  # line breaks can defeat the masking of secrets.
  def self.upload_options(title:, version:)
    {
      distribute_external: true,
      submit_beta_review: true,
      notify_external_testers: true,
      groups: [GROUP],
      changelog: "#{title} #{version}. What changed: #{RELEASES}",
    }
  end

  # Apple reviews one build per version and platform at a time, so a retried release replaces
  # its own waiting build. Fastlane's option for this ignores the platform and would withdraw
  # Hub for iPhone when Hub for Mac follows.
  def self.waiting_builds(version:, platform:)
    {
      "betaAppReviewSubmission.betaReviewState" => "WAITING_FOR_REVIEW,IN_REVIEW",
      "expired" => false,
      "preReleaseVersion.version" => version,
      "preReleaseVersion.platform" => PLATFORMS.fetch(platform),
    }
  end
end
