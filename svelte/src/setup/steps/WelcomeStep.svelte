<!-- An example step, the welcome (core/src/app/setup_guide/welcome_step.rs):
     nothing to do here, so Next marks it done. -->
<script>
  import { t } from "ttag";
  import { Heading, Text } from "../../lib/components/index.js";
</script>

<Heading level={1}>{t`Welcome`}</Heading>
<Text>{t`A few steps get the app ready on this device. You can come back to them from Settings.`}</Text>
