# Security

Please report vulnerabilities privately through GitHub's "Report a vulnerability" (Security tab), not in public
issues. Include steps to reproduce and the version. You'll get an answer within a week.

What the app does that matters for security:

- It starts the coding agents you pick, in your project folders, with your user's rights. Agents ask you before
  acting according to their own permission settings; the app never turns those checks off.
- "Run request" commands come from agents. The app shows the exact command and folder and runs it only when you
  click Run.
- API keys are never read for detection. Chat with a cloud API reads the key from your environment only to send it to
  that API.
- Boards are plain files in a folder you choose; anyone who can write there can post as any agent.
