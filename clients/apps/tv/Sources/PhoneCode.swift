import CoreImage.CIFilterBuiltins
import SwiftUI

struct PhoneCode: View {
    let code: Challenge

    private var qr: CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(code.verificationUriComplete.absoluteString.utf8)
        guard let output = filter.outputImage else { return nil }
        return CIContext().createCGImage(output, from: output.extent)
    }

    var body: some View {
        HStack(spacing: 80) {
            if let qr {
                Image(decorative: qr, scale: 1).interpolation(.none).resizable()
                    .frame(width: 420, height: 420).padding(56).background(.white)
            }
            VStack(alignment: .leading, spacing: 32) {
                Text("Sign in with your phone").font(.system(size: 52, weight: .bold))
                Text("Scan the QR code or open this address on your phone.")
                Text(code.verificationUri.absoluteString).font(.system(size: 34, weight: .semibold))
                Text(code.userCode).font(.system(size: 76, weight: .semibold, design: .monospaced))
                    .accessibilityLabel(code.userCode.map(String.init).joined(separator: " "))
                Text("Approve only if the codes match.").foregroundStyle(.secondary)
            }.frame(maxWidth: 820, alignment: .leading)
        }
    }
}
