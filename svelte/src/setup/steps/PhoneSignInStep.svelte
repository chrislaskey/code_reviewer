<!-- Arc's skippable step on a desktop that runs its own server
     (core/src/app/setup_guide/phone_sign_in_step.rs): the QR code a phone
     signs in to this Mac's server with, as in Settings. It has nothing to
     check, so Next marks it done. -->
<script>
  import { t } from "ttag";
  import PhoneSignInQrCode from "../../lib/PhoneSignInQrCode.svelte";
  import { Heading, Text } from "../../lib/components/index.js";
</script>

<Heading level={1}>{t`Sign in from your phone`}</Heading>
<Text>{t`Use Arc on your iPhone with this Mac's server. You can find this code later in Settings.`}</Text>
<PhoneSignInQrCode />
