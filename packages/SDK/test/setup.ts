import '@hilbras/omnicode-addons';
import '@hilbras/omnicode-memory';
import '@hilbras/omnicode-tools';

import { activateOmnicodeBuiltIns } from '@hilbras/omnicode-sdk';

activateOmnicodeBuiltIns({
  tools: () => {},
  addons: () => {},
  memory: () => {},
});