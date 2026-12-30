import { userQr } from "./qr";
import { profileShareUrl } from "./profileLink";
import { copyText } from "./clipboard";
/** An invitation to contact the user, not a registration/admission token.
 * No private relay address is copied by default. */
export async function copyContactInvitation(username:string,relay="",uid=""):Promise<boolean>{
 if(!/^[a-z0-9_.]{3,32}$/i.test(username))return false;
 return copyText(await profileShareUrl(username,relay,uid) ?? userQr(username));
}
