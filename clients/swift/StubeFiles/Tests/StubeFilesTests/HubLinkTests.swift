import Foundation
import Testing

@testable import StubeFiles

private let uuid = "0190aa00-0000-7000-8000-000000000001"

@Test func aFileOpensInHubByItsAddress() {
    #expect(
        HubLink.url(to: "stube:files:file:\(uuid)", on: "https://home.example.org")?.absoluteString
            == "dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffile%2Fstube%3Afiles%3Afile%3A\(uuid)")
    #expect(
        HubLink.url(to: "stube:files:folder:\(uuid)", on: "http://10.0.0.2:8080/")?.absoluteString
            == "dev.stube.general:/open?url=http%3A%2F%2F10.0.0.2%3A8080%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A\(uuid)"
    )
}

@Test(arguments: [
    "NSFileProviderRootContainerItemIdentifier", "stube:photos:asset:\(uuid)", "stube:files:file:", "stube:files:file:a/b",
]) func nothingElseOpensInHub(id: String) {
    #expect(HubLink.url(to: id, on: "https://home.example.org") == nil)
}
