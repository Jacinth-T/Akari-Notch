
/** Rust error code → short sentence. */
export function errorText(code: string): string {
  switch (code) {
    case "missing":
      return "Name and password are missing";
    case "secret":
      return "Invalid key";
    case "not-otp":
      return "Not a 2FA QR code";
    case "no-image":
      return "No image in the clipboard";
    case "no-qr":
      return "No QR code found";
    case "no-scan":
      return "Paste a QR code or enter the key first";
    case "clipboard":
      return "Clipboard busy, try again";
    case "hello-cancel":
      return "Cancelled";
    case "hello-failed":
      return "Windows Hello didn't work";
    case "hello-missing":
      return "Windows Hello key is missing";
    case "unreadable":
      return "Vault can't be read";
    default:
      return code;
  }
}
